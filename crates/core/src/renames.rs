//! Which added file is a deleted one with another name (docs/spec.md, section 4.4, G7).
//!
//! The steps, the numbers and the order are the ones of Git, so that the answer is the one of `git diff -M`.

use crate::Error;
use crate::objects::Objects;
use crate::status::ChangeKind;
use gix::ObjectId;
use gix::bstr::{BStr, BString, ByteSlice as _};
use gix::index::entry::Mode;
use gix::objs::Kind;
use std::cell::OnceCell;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};

/// The score of two files with the same content.
const MAX_SCORE: u64 = 60_000;
/// Half of the content is the same.
const MIN_SCORE: u64 = MAX_SCORE / 2;
/// Enough when no other file has the same name, without a look at the others.
const MIN_SAME_NAME: u64 = MAX_SCORE * 3 / 4;

/// Git keeps this many candidates for each file.
const CANDIDATES: usize = 4;

/// With more pairs than this, Git does not compare each file with all the others.
const MAX_PAIRS: usize = 1_000 * 1_000;

/// Git has no limit for the next three, and a project made to waste time and memory would use that. Over
/// them, only a file with the same content counts.
const MAX_BYTES: u64 = 10 * 1024 * 1024;
const MAX_ALL_BYTES: u64 = 200 * 1024 * 1024;
const MAX_STEPS: usize = 1_000_000_000;

pub(crate) struct File {
    /// From the root of the repository.
    pub path: BString,
    pub mode: Mode,
    pub id: ObjectId,
    /// Only for one that Git does not keep yet.
    pub content: Option<Vec<u8>>,
}

impl File {
    fn name(&self) -> &BStr {
        let start = self.path.rfind_byte(b'/').map_or(0, |at| at + 1);
        self.path[start..].as_bstr()
    }

    fn is_regular(&self) -> bool {
        self.mode == Mode::FILE || self.mode == Mode::FILE_EXECUTABLE
    }
}

/// What to show of the files that are only on one side: the path, the type of the change and the old path. Both
/// lists must be in the order of the path.
pub(crate) fn changes(
    objects: &Objects,
    deleted: Vec<File>,
    added: Vec<File>,
) -> Vec<(BString, ChangeKind, Option<BString>)> {
    let from = find(objects, &deleted, &added);
    let mut deleted: Vec<_> = deleted.into_iter().map(|file| Some(file.path)).collect();
    let added = added.into_iter().zip(from);
    let mut all: Vec<_> = added
        .map(
            |(file, from)| match from.and_then(|ix| deleted[ix].take()) {
                Some(from) => (file.path, ChangeKind::Renamed, Some(from)),
                None => (file.path, ChangeKind::Added, None),
            },
        )
        .collect();
    let deleted = deleted.into_iter().flatten();
    all.extend(deleted.map(|path| (path, ChangeKind::Deleted, None)));
    all
}

/// For each added file, the position of the deleted one that it was. A file that cannot be read is like no
/// other.
fn find(objects: &Objects, deleted: &[File], added: &[File]) -> Vec<Option<usize>> {
    let mut found = Found {
        from: vec![None; added.len()],
        used: vec![false; deleted.len()],
    };
    if deleted.is_empty() || added.is_empty() {
        return found.from;
    }
    same_content(deleted, added, &mut found);
    if found.is_over() {
        return found.from;
    }
    let old = Contents::of(objects, deleted, |ix| !found.used[ix]);
    let new = Contents::of(objects, added, |ix| found.from[ix].is_none());
    if old.total.saturating_add(new.total) <= MAX_ALL_BYTES {
        same_name(&old, &new, &mut found);
        most_alike(&old, &new, &mut found);
    }
    found.from
}

struct Found {
    from: Vec<Option<usize>>,
    /// The deleted files that already have a new name.
    used: Vec<bool>,
}

impl Found {
    fn add(&mut self, old: usize, new: usize) {
        self.from[new] = Some(old);
        self.used[old] = true;
    }

    fn is_over(&self) -> bool {
        self.used.iter().all(|used| *used) || self.from.iter().all(Option::is_some)
    }
}

/// Files with the same content, first the ones that also have the same name in another folder.
fn same_content(deleted: &[File], added: &[File], found: &mut Found) {
    // A regular file may become executable, and a link is only like another link.
    let key = |file: &File| (file.id, (!file.is_regular()).then_some(file.mode.bits()));
    let mut by_name: HashMap<_, VecDeque<usize>> = HashMap::new();
    let mut by_content: HashMap<_, VecDeque<usize>> = HashMap::new();
    for (ix, file) in deleted.iter().enumerate() {
        let of_name = by_name.entry((key(file), file.name())).or_default();
        of_name.push_back(ix);
        by_content.entry(key(file)).or_default().push_back(ix);
    }
    for (new, file) in added.iter().enumerate() {
        let first = |all: Option<&mut VecDeque<usize>>| {
            let all = all?;
            while let Some(old) = all.pop_front() {
                if !found.used[old] {
                    return Some(old);
                }
            }
            None
        };
        let old = first(by_name.get_mut(&(key(file), file.name())));
        if let Some(old) = old.or_else(|| first(by_content.get_mut(&key(file)))) {
            found.add(old, new);
        }
    }
}

/// Files with a name that only one of the deleted and one of the added have.
fn same_name(old: &Contents, new: &Contents, found: &mut Found) {
    fn unique(files: &[File], is_left: impl Fn(usize) -> bool) -> HashMap<&BStr, usize> {
        // `None` for a name that is there twice.
        let mut all: HashMap<&BStr, Option<usize>> = HashMap::new();
        for (ix, file) in files.iter().enumerate().filter(|(ix, _)| is_left(*ix)) {
            match all.entry(file.name()) {
                Entry::Occupied(mut other) => *other.get_mut() = None,
                Entry::Vacant(place) => {
                    place.insert(Some(ix));
                }
            }
        }
        let all = all.into_iter();
        all.filter_map(|(name, ix)| Some((name, ix?))).collect()
    }
    let old_names = unique(old.files, |ix| !found.used[ix]);
    let new_names = unique(new.files, |ix| found.from[ix].is_none());
    for (name, from) in old_names {
        if let Some(&to) = new_names.get(name)
            && score(old, from, new, to) >= MIN_SAME_NAME
        {
            found.add(from, to);
        }
    }
}

#[derive(Clone, Copy)]
struct Candidate {
    old: usize,
    new: usize,
    score: u64,
    same_name: bool,
}

impl Candidate {
    fn rank(&self) -> (u64, bool) {
        (self.score, self.same_name)
    }
}

/// Compares each file that is left with all the others, and takes the pairs from the most alike.
fn most_alike(old: &Contents, new: &Contents, found: &mut Found) {
    let left = |all: &[bool]| -> Vec<usize> { (0..all.len()).filter(|ix| !all[*ix]).collect() };
    let olds = left(&found.used);
    let news = left(&found.from.iter().map(Option::is_some).collect::<Vec<_>>());
    if olds.len().saturating_mul(news.len()) > MAX_PAIRS {
        return;
    }
    let mut steps = 0;
    let mut all = vec![];
    for &to in &news {
        let mut best: Vec<Candidate> = vec![];
        for &from in &olds {
            let candidate = Candidate {
                old: from,
                new: to,
                score: score(old, from, new, to),
                same_name: old.files[from].name() == new.files[to].name(),
            };
            steps += 1 + old.read_parts(from) + new.read_parts(to);
            if steps > MAX_STEPS {
                return;
            }
            if best.len() < CANDIDATES {
                best.push(candidate);
                continue;
            }
            // The first of the worst ones, as in Git: the order decides between two that are as good.
            let worst = (0..CANDIDATES).min_by_key(|ix| best[*ix].rank()).unwrap();
            if candidate.rank() > best[worst].rank() {
                best[worst] = candidate;
            }
        }
        all.extend(best);
    }
    all.retain(|candidate| candidate.score >= MIN_SCORE);
    all.sort_by_key(|candidate| std::cmp::Reverse(candidate.rank()));
    for Candidate { old, new, .. } in all {
        if found.from[new].is_none() && !found.used[old] {
            found.add(old, new);
        }
    }
}

/// How much of the content of a file is in the other, up to [`MAX_SCORE`].
fn score(old: &Contents, from: usize, new: &Contents, to: usize) -> u64 {
    let (Some(old_size), Some(new_size)) = (old.sizes[from], new.sizes[to]) else {
        return 0;
    };
    let (max, min) = (old_size.max(new_size), old_size.min(new_size));
    // Not even with everything from the smaller one. This way most files are never read.
    if min == 0 || max * (MAX_SCORE - MIN_SCORE) < (max - min) * MAX_SCORE {
        return 0;
    }
    let (old, new) = (old.parts(from), new.parts(to));
    let (mut a, mut b, mut same) = (0, 0, 0);
    while let (Some((part, count)), Some((other, others))) = (old.get(a), new.get(b)) {
        if part == other {
            same += u64::from(*count.min(others));
        }
        a += usize::from(part <= other);
        b += usize::from(other <= part);
    }
    same * MAX_SCORE / max
}

/// The hash of each different part of a file, in order, and how many bytes have it.
type Parts = Vec<(u32, u32)>;

/// The files of one side, read when something needs them.
struct Contents<'a> {
    objects: &'a Objects,
    files: &'a [File],
    /// `None` for one that is not compared.
    sizes: Vec<Option<u64>>,
    total: u64,
    parts: Vec<OnceCell<Parts>>,
}

impl<'a> Contents<'a> {
    fn of(objects: &'a Objects, files: &'a [File], is_left: impl Fn(usize) -> bool) -> Self {
        let size = |(ix, file): (usize, &File)| {
            let size = match &file.content {
                _ if !is_left(ix) || !file.is_regular() => return None,
                Some(content) => content.len() as u64,
                None => objects.size(&file.id).ok()?,
            };
            Some(size).filter(|size| *size <= MAX_BYTES)
        };
        let sizes: Vec<_> = files.iter().enumerate().map(size).collect();
        Self {
            objects,
            files,
            total: sizes.iter().flatten().sum(),
            sizes,
            parts: files.iter().map(|_| OnceCell::new()).collect(),
        }
    }

    fn parts(&self, ix: usize) -> &Parts {
        self.parts[ix].get_or_init(|| {
            let (file, mut buffer) = (&self.files[ix], vec![]);
            let content: Result<_, Error> = match &file.content {
                Some(content) => Ok(&**content),
                None => self.objects.read(&file.id, Kind::Blob, &mut buffer),
            };
            content.map_or(vec![], split)
        })
    }

    /// How many parts were already read.
    fn read_parts(&self, ix: usize) -> usize {
        self.parts[ix].get().map_or(0, Vec::len)
    }
}

/// Cuts at the end of each line, and after 64 bytes. The hash must be the one of Git, because it gives the same
/// one to some parts that are different.
fn split(content: &[u8]) -> Parts {
    // As Git finds out if a file is binary.
    let is_text = !content[..content.len().min(8_000)].contains(&0);
    let mut parts = vec![];
    let (mut a, mut b, mut length) = (0_u32, 0_u32, 0);
    let mut bytes = content.iter().peekable();
    while let Some(&byte) = bytes.next() {
        // CRLF is the same as LF.
        if is_text && byte == b'\r' && bytes.peek() == Some(&&b'\n') {
            continue;
        }
        let old = a;
        a = ((a << 7) ^ (b >> 25)).wrapping_add(byte.into());
        b = (b << 7) ^ (old >> 25);
        length += 1;
        if length == 64 || byte == b'\n' || bytes.peek().is_none() {
            parts.push((a.wrapping_add(b.wrapping_mul(0x61)) % 107_927, length));
            (a, b, length) = (0, 0, 0);
        }
    }
    parts.sort_unstable();
    parts.dedup_by(|next, kept| {
        let is_same = next.0 == kept.0;
        if is_same {
            kept.1 += next.1;
        }
        is_same
    });
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_cut_in_lines_and_long_ones_in_parts() {
        let sizes = |content: &[u8]| {
            let mut sizes: Vec<_> = split(content).iter().map(|(_, size)| *size).collect();
            sizes.sort();
            sizes
        };
        assert_eq!(sizes(b""), [0_u32; 0]);
        assert_eq!(sizes(b"a\na\nlonger"), [4, 6]);
        assert_eq!(sizes(&[b'x'; 100]), [36, 64]);
        assert_eq!(split(b"a\r\nb\r\n"), split(b"a\nb\n"));
        assert_ne!(split(b"\0a\r\nb\r\n"), split(b"\0a\nb\n"));
    }
}
