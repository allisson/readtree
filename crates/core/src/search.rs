//! Searches the whole project for a text (docs/spec.md, section 4.2, C8).

use crate::find::Walk;
use crate::path::{RelPath, resolve};
use crate::{Error, read};
use regex::{Regex, RegexBuilder};
use std::collections::BTreeMap;
use std::future::poll_fn;
use std::mem::take;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};
use std::thread;

/// The search stops here and says there are more.
pub const MAX_HITS: usize = 2000;

/// A file over this size is skipped.
const MAX_SEARCHED_BYTES: u64 = 5 * 1024 * 1024;

/// How much of the line shows before the match, and in all, in characters.
const BEFORE: usize = 12;
const EXCERPT: usize = 200;

/// What to search for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub term: String,
    pub match_case: bool,
    /// The term is a regular expression, which looks at one line at a time.
    pub regex: bool,
}

impl Query {
    fn compile(&self) -> Result<Regex, Error> {
        let pattern = match self.regex {
            true => self.term.clone(),
            false => regex::escape(&self.term),
        };
        let built = RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .build();
        built.map_err(|e| {
            // The lines before the last one show where the problem is, and need a font for code.
            let why = e.to_string();
            let why = why.lines().last().unwrap_or_default();
            Error::InvalidPattern(why.trim_start_matches("error: ").into())
        })
    }
}

/// A line with the text. Only its first match counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// Starts at zero.
    pub line: usize,
    /// Where the match is in the line, in bytes.
    pub columns: Range<usize>,
    /// The part of the line around the match, and where the match is in it.
    pub excerpt: String,
    pub marked: Range<usize>,
}

/// A file with at least one hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: RelPath,
    pub hits: Vec<Hit>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: bool,
    /// It stopped at the limit.
    pub more: bool,
    pub hits: usize,
    pub files: usize,
    /// Files skipped because of their size and of their encoding.
    pub large: usize,
    pub encoding: usize,
    /// Files and folders that could not be read.
    pub unread: usize,
    /// The search could not even start.
    pub error: Option<Error>,
}

#[derive(Default)]
struct State {
    /// Files finished before one that comes first, by their place in the order.
    waiting: BTreeMap<usize, Outcome>,
    next: usize,
    found: Vec<Found>,
    progress: Progress,
    news: bool,
    waker: Option<Waker>,
}

type Outcome = Result<Option<Found>, Error>;

struct Shared {
    state: Mutex<State>,
    stop: AtomicBool,
}

/// A search that is running. Dropping it stops the search.
pub struct Search(Arc<Shared>);

impl Drop for Search {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

impl Search {
    pub(crate) fn start(root: PathBuf, named: PathBuf, query: Query) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            stop: AtomicBool::new(false),
        });
        let run = shared.clone();
        thread::spawn(move || {
            let result = search(&run, &root, &named, &query);
            let mut state = run.lock();
            state.progress.done = true;
            state.progress.error = result.err();
            state.tell();
        });
        Self(shared)
    }

    /// Waits until there is something new to `take`. It never returns after the last one.
    pub async fn changed(&self) {
        poll_fn(|cx| {
            let mut state = self.0.lock();
            if state.news {
                return Poll::Ready(());
            }
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// The files found since the last call, in the order of the tree, and how the search is going.
    pub fn take(&self) -> (Vec<Found>, Progress) {
        let mut state = self.0.lock();
        state.news = false;
        (take(&mut state.found), state.progress.clone())
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn finish(&self, place: usize, outcome: Outcome) {
        let mut state = self.lock();
        state.waiting.insert(place, outcome);
        loop {
            let next = state.next;
            let Some(outcome) = state.waiting.remove(&next) else {
                return;
            };
            state.next += 1;
            if state.progress.more {
                return;
            }
            match outcome {
                Ok(None) | Err(Error::Binary | Error::NotFound | Error::NotAFile) => {}
                Ok(Some(found)) => {
                    state.add(found);
                    if state.progress.more {
                        self.stop.store(true, Ordering::Relaxed);
                    }
                }
                Err(Error::Large(_) | Error::TooLarge(_)) => state.progress.large += 1,
                Err(Error::UnsupportedEncoding) => state.progress.encoding += 1,
                Err(_) => state.progress.unread += 1,
            }
        }
    }
}

impl State {
    fn add(&mut self, mut found: Found) {
        let left = MAX_HITS - self.progress.hits;
        self.progress.more = found.hits.len() > left;
        found.hits.truncate(left);
        if !found.hits.is_empty() {
            self.progress.hits += found.hits.len();
            self.progress.files += 1;
            self.found.push(found);
        }
        self.tell();
    }

    fn tell(&mut self) {
        self.news = true;
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

fn search(shared: &Shared, root: &Path, named: &Path, query: &Query) -> Result<(), Error> {
    if query.term.is_empty() {
        return Ok(());
    }
    let term = query.compile()?;
    let mut walk = Walk::new(root)?;
    // The limit keeps the list of files from growing far ahead of the reading.
    let (give, files) = sync_channel::<(usize, RelPath)>(1024);
    let files = Arc::new(Mutex::new(files));
    let threads = thread::available_parallelism().map_or(4, |n| n.get().min(8));
    thread::scope(|scope| {
        for _ in 0..threads {
            let (files, term) = (files.clone(), &term);
            scope.spawn(move || {
                while !shared.stop.load(Ordering::Relaxed) {
                    // In its own line, so that the others do not wait for this file.
                    let next = files.lock().unwrap().recv();
                    let Ok((place, path)) = next else { return };
                    let read = resolve(root, named, &path)
                        // The same text that opening the file shows, so the lines are the same.
                        .and_then(|file| read::load(&file, MAX_SEARCHED_BYTES));
                    let found = read.map(|text| {
                        let hits = match query.regex {
                            true => hits_by_line(&text, term, &shared.stop),
                            false => hits(&text, term),
                        };
                        (!hits.is_empty()).then_some(Found { path, hits })
                    });
                    shared.finish(place, found);
                }
            });
        }
        // Giving a file fails when every thread has stopped, but only if none is left to receive it.
        drop(files);
        for file in walk.by_ref().enumerate() {
            if give.send(file).is_err() {
                break;
            }
        }
        drop(give);
    });
    shared.lock().progress.unread += walk.unread;
    Ok(())
}

/// Up to one more than the limit, to know that there are more.
fn hits(text: &str, term: &Regex) -> Vec<Hit> {
    let mut hits = vec![];
    let (mut line, mut counted, mut from) = (0, 0, 0);
    while hits.len() <= MAX_HITS
        && let Some(found) = term.find_at(text, from)
    {
        let start = text[..found.start()].rfind('\n').map_or(0, |at| at + 1);
        let end = text[found.end()..].find('\n');
        let end = end.map_or(text.len(), |at| found.end() + at);
        line += text[counted..start].bytes().filter(|b| *b == b'\n').count();
        counted = start;
        let columns = found.start() - start..found.end() - start;
        hits.push(hit(line, &text[start..end], columns));
        from = end;
    }
    hits
}

/// The same for a regular expression. In the whole text, one such as `\s+` would go from a line to the next,
/// and one that reads to the end of the text from each line would never finish.
fn hits_by_line(text: &str, term: &Regex, stop: &AtomicBool) -> Vec<Hit> {
    let mut hits = vec![];
    // Without the end of each line, `\r\n` too, so that `$` finds it.
    for (ix, line) in text.lines().enumerate() {
        if hits.len() > MAX_HITS || stop.load(Ordering::Relaxed) {
            break;
        }
        if let Some(found) = term.find(line) {
            hits.push(hit(ix, line, found.range()));
        }
    }
    hits
}

fn hit(line: usize, text: &str, columns: Range<usize>) -> Hit {
    let (excerpt, marked) = excerpt(text, columns.clone());
    Hit {
        line,
        columns,
        excerpt,
        marked,
    }
}

fn excerpt(line: &str, found: Range<usize>) -> (String, Range<usize>) {
    let indent = line.len() - line.trim_start().len();
    let start = line[..found.start].char_indices().rev().nth(BEFORE - 1);
    let start = start.map_or(0, |(at, _)| at).max(indent.min(found.start));
    let rest = &line[start..];
    let end = rest.char_indices().nth(EXCERPT).map_or(rest.len(), |c| c.0);
    let dots = if start > indent { "…" } else { "" };
    // The space keeps the places of the bytes, and a tab would leave a hole in a short text.
    let excerpt = format!("{dots}{}", rest[..end].trim_end().replace('\t', " "));
    let at = |place: usize| (place - start + dots.len()).min(excerpt.len());
    let marked = at(found.start)..at(found.end);
    (excerpt, marked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(text: &str, term: &str, match_case: bool) -> Vec<(usize, Range<usize>, String)> {
        let term = query(term, match_case, false).compile().unwrap();
        places(hits(text, &term))
    }

    fn query(term: &str, match_case: bool, regex: bool) -> Query {
        let term = term.into();
        Query {
            term,
            match_case,
            regex,
        }
    }

    fn places(hits: Vec<Hit>) -> Vec<(usize, Range<usize>, String)> {
        let place = |h: Hit| {
            // Panics if it cuts a character.
            let _ = &h.excerpt[h.marked.clone()];
            (h.line, h.columns, h.excerpt)
        };
        hits.into_iter().map(place).collect()
    }

    #[test]
    fn a_regular_expression_looks_at_one_line_at_a_time() {
        let find = |text: &str, term: &str| -> Vec<_> {
            let term = query(term, false, true).compile().unwrap();
            let hits = places(hits_by_line(text, &term, &AtomicBool::new(false)));
            hits.into_iter().map(|(line, at, _)| (line, at)).collect()
        };
        let text = "fn a() {\r\n\tB1 b22\r\n\r\n}\r\n";
        assert_eq!(find(text, r"b\d+"), [(1, 1..3)]);
        assert_eq!(find(text, r"(?-i)b\d+"), [(1, 4..7)]);
        // The start and the end are the ones of each line, without its `\r`.
        assert_eq!(find(text, r"^\S+$"), [(3, 0..1)]);
        assert_eq!(find(text, r"\A\s+b|\{\z"), [(0, 7..8), (1, 0..2)]);
        assert_eq!(find(text, r"\{\s*b"), []);
        assert_eq!(find(text, r"(?s)\{.*\}"), []);
        // One that finds nothing in the line still finds the line, such as an empty one.
        assert_eq!(find(text, "^$"), [(2, 0..0)]);
        assert_eq!(find("é\n", "|x"), [(0, 0..0)]);
        assert_eq!(find("", "^"), []);
    }

    #[test]
    fn a_wrong_regular_expression_says_why() {
        let why = |term: &str| match query(term, false, true).compile() {
            Err(Error::InvalidPattern(why)) => why,
            other => panic!("{other:?}"),
        };
        assert_eq!(why("a("), "unclosed group");
        assert!(why(r"(\w{500}){500}").contains("size limit"));
        // As a literal text, it is only a text.
        assert!(query("a(", false, false).compile().is_ok());
    }

    #[test]
    fn gives_each_line_once_with_its_number() {
        let text = "\n  a.b a.b\r\n\naxb\n\tÁ.B";
        assert_eq!(find(text, "a.b", true), [(1, 2..5, "a.b a.b".into())]);
        assert_eq!(find(text, "á.b", false), [(4, 1..5, "Á.B".into())]);
        assert_eq!(find(text, "á.b", true), []);
        assert_eq!(find("a", "aa", true), []);
        assert_eq!(find("a  b ", " ", true), [(0, 1..2, "a  b".into())]);
        assert_eq!(find("  ", " ", true).len(), 1);
    }

    #[test]
    fn a_long_line_gives_a_short_excerpt() {
        let line = format!("{}term{}", "é".repeat(1000), "ü".repeat(1000));
        let [(0, columns, excerpt)] = &find(&line, "TERM", false)[..] else {
            panic!()
        };
        assert_eq!(*columns, 2000..2004);
        assert!(excerpt.starts_with(&format!("…{}term", "é".repeat(BEFORE))));
        assert_eq!(excerpt.chars().count(), EXCERPT + 1);
        // A term longer than the excerpt.
        assert_eq!(find(&line, &line, true).len(), 1);
    }
}
