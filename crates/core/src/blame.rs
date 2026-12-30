//! Which commit wrote each line of a file (docs/spec.md, section 4.8).
//!
//! The steps are the ones of Git, so that the answer is the one of `git blame`: a line that a parent also has
//! came from it, and one that no parent has is of the commit.

use crate::Error;
use crate::alike::Older;
use crate::diff::{hunks, on_disk};
use crate::git::{Ignored, bytes_of, hash_kind, head_commit, ignored_commits, local_config, read};
use crate::history::{Commit, CommitId, Parsed, Stored, cuts, renamed_from};
use crate::objects::Objects;
use crate::path::RelPath;
use crate::read::{check_size, decode, limit};
use crate::renames::{self, File};
use crate::status::{Loaded, mode_of, rel};
use gix::ObjectId;
use gix::bstr::{BStr, BString, ByteSlice as _};
use gix::index::entry::Mode;
use gix::objs::Kind;
use gix::objs::tree::EntryKind;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Weak};

#[derive(Debug, PartialEq, Eq)]
pub struct Blame {
    /// The ones that wrote some line. One may be here twice, when two of its files became this one.
    pub commits: Vec<BlamedCommit>,
    /// All the lines of the file, in order.
    pub runs: Vec<Run>,
    /// Where the lines of each commit were in the version before it, in order.
    places: Vec<Place>,
    /// What it was read from.
    source: Source,
}

#[derive(Debug, PartialEq, Eq)]
struct Place {
    /// The first line, in the file of the [`Blame`].
    start: usize,
    /// The lines that these ones replaced, from the one in the place of the first. It has one at least.
    old: Range<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BlamedCommit {
    pub commit: Commit,
    /// The name of the file in the commit, and the one before it when the commit changed that. `None` when it
    /// was outside the project.
    pub file: Option<(RelPath, Option<RelPath>)>,
    /// The first parent, and the name of the file there. `None` when it did not have the file, or had it outside
    /// the project. In a shallow clone, the parent may be missing.
    pub before: Option<(CommitId, RelPath)>,
}

/// Lines in a row that came from the same commit.
#[derive(Debug, PartialEq, Eq)]
pub struct Run {
    /// From zero.
    pub lines: Range<usize>,
    /// The position in [`Blame::commits`]. `None` for lines that are in no commit yet.
    pub commit: Option<usize>,
}

impl Blame {
    /// Whether a file with the commits to ignore could not be used, so some of them may be here.
    pub fn misses_ignored(&self) -> bool {
        self.source.ignored.is_partial
    }

    /// How many lines the file has. The empty one after the last end of line does not count.
    pub fn lines(&self) -> usize {
        self.runs.last().map_or(0, |run| run.lines.end)
    }

    pub fn run_at(&self, line: usize) -> Option<&Run> {
        let ix = self.runs.partition_point(|run| run.lines.end <= line);
        self.runs.get(ix)
    }

    pub fn commit_of(&self, run: &Run) -> Option<&BlamedCommit> {
        run.commit.map(|ix| &self.commits[ix])
    }

    /// The version of the file from before the commit of a line, with the line that was in the same place there, or
    /// the closest one. `None` when there is nothing before.
    pub fn before(&self, line: usize) -> Option<(CommitId, &RelPath, usize)> {
        let (commit, file) = self.commit_of(self.run_at(line)?)?.before.as_ref()?;
        let after = self.places.partition_point(|place| place.start <= line);
        let Place { start, old } = self.places.get(after.checked_sub(1)?)?;
        Some((*commit, file, (old.start + line - start).min(old.end - 1)))
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Source {
    /// The current commit, and the ones that a merge in progress brings. Or only the one that was asked for.
    tips: Vec<ObjectId>,
    content: ObjectId,
    file: RelPath,
    ignored: Ignored,
}

/// Lines that may have come from a version of the file.
#[derive(Clone, Copy)]
struct Part {
    /// In the file on the disk.
    start: usize,
    /// In that version.
    here: usize,
    count: usize,
}

struct Version {
    /// From the root of the repository.
    path: BString,
    id: ObjectId,
}

/// What a commit needs to be followed.
struct Step {
    tree: ObjectId,
    parents: Vec<ObjectId>,
    date: i64,
}

/// What was already read of the repository.
struct Known<'a> {
    objects: &'a Objects,
    cuts: HashSet<ObjectId>,
    commits: HashMap<ObjectId, Rc<Step>>,
    /// What a folder has with a name. Most commits do not change the folders of the file.
    inside: HashMap<(ObjectId, BString), Option<(EntryKind, ObjectId)>>,
    /// The contents read last, because the older version of a step is the newer one of the next.
    last: Vec<(ObjectId, Rc<Vec<u8>>)>,
}

impl<'a> Known<'a> {
    fn new(objects: &'a Objects, cuts: HashSet<ObjectId>) -> Self {
        Self {
            objects,
            cuts,
            commits: HashMap::new(),
            inside: HashMap::new(),
            last: vec![],
        }
    }

    fn commit(&mut self, id: ObjectId) -> Result<Rc<Step>, Error> {
        if let Some(step) = self.commits.get(&id) {
            return Ok(step.clone());
        }
        let commit = Parsed::of(self.objects, &id, &self.cuts)?;
        let step = Rc::new(Step {
            tree: commit.tree,
            parents: commit.parents,
            date: commit.committed,
        });
        self.commits.insert(id, step.clone());
        Ok(step)
    }

    /// The regular file that a recorded folder has at `path`.
    fn version(&mut self, tree: ObjectId, path: &BStr) -> Result<Option<Version>, Error> {
        let mut found = Some((EntryKind::Tree, tree));
        for name in path.split_str("/") {
            let Some((EntryKind::Tree, tree)) = found else {
                return Ok(None);
            };
            let key = (tree, BString::from(name));
            found = match self.inside.get(&key) {
                Some(found) => *found,
                None => {
                    let found = self.objects.at(tree, name.as_bstr())?;
                    self.inside.insert(key, found);
                    found
                }
            };
        }
        let regular = [EntryKind::Blob, EntryKind::BlobExecutable];
        let found = found.filter(|(kind, _)| regular.contains(kind));
        Ok(found.map(|(_, id)| Version {
            path: path.to_owned(),
            id,
        }))
    }

    fn text(&mut self, id: ObjectId) -> Result<Rc<Vec<u8>>, Error> {
        if let Some((_, text)) = self.last.iter().find(|(other, _)| *other == id) {
            return Ok(text.clone());
        }
        let mut content = vec![];
        self.objects.read(&id, Kind::Blob, &mut content)?;
        Ok(self.add(id, content))
    }

    fn add(&mut self, id: ObjectId, content: Vec<u8>) -> Rc<Vec<u8>> {
        let content = Rc::new(as_lines(content));
        self.last.truncate(1);
        self.last.insert(0, (id, content.clone()));
        content
    }
}

/// Git compares the bytes. Only in UTF-16 they are not the lines of the text on the screen.
fn as_lines(content: Vec<u8>) -> Vec<u8> {
    match *content {
        [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] => match decode(content.clone()) {
            Ok(text) => text.into(),
            Err(_) => content,
        },
        _ => content,
    }
}

/// `None` without Git, and for a symbolic link, whose text on the screen is the one of another file. It gives
/// `last` back when nothing changed since then, and stops when nothing else holds `wanted`.
pub(crate) fn blame(
    root: &Path,
    file: &RelPath,
    large: bool,
    last: Option<Arc<Blame>>,
    wanted: &Weak<()>,
) -> Result<Option<Arc<Blame>>, Error> {
    let Some(loaded) = Loaded::of(root)? else {
        return Ok(None);
    };
    let (repo, objects) = (&loaded.rules.opened.repo, &loaded.objects);
    let mut path = loaded.prefix.clone();
    path.extend_from_slice(&bytes_of(file.as_path())?);
    let entry = loaded.index.entry_by_path(path.as_bstr());
    let entry = entry.map(|e| (e.mode, e.id));
    let side = on_disk(&loaded, path.as_bstr(), entry, limit(large))?.ok_or(Error::NotFound)?;
    if side.mode != Mode::FILE && side.mode != Mode::FILE_EXECUTABLE {
        return Ok(None);
    }
    let kind = hash_kind(&loaded.rules.opened.config);
    let content = gix::objs::compute_hash(kind, Kind::Blob, &side.content);
    let content = content.map_err(|e| Error::Other(e.to_string()))?;
    let mut tips = Vec::from_iter(head_commit(repo)?);
    let merged = read(&repo.git_dir.join("MERGE_HEAD"))?.unwrap_or_default();
    tips.extend(merged.lines().filter_map(|l| ObjectId::from_hex(l).ok()));
    let source = Source {
        tips,
        content,
        file: file.clone(),
        ignored: ignored_commits(repo, &loaded.rules.opened.config),
    };
    if let Some(last) = last.filter(|last| last.source == source) {
        return Ok(Some(last));
    }

    let mut known = Known::new(objects, cuts(repo)?);
    let all = all_of(&known.add(content, side.content.clone()));
    let version = Version { path, id: content };
    // For Git, the files that the index names are one more commit, with this one as it is on the disk.
    let old_name = |tree: ObjectId| {
        let names: HashSet<_> = loaded
            .index
            .entries()
            .iter()
            .map(|e| e.path(&loaded.index))
            .collect();
        if !names.contains(version.path.as_bstr()) {
            return Ok(None);
        }
        let mut files = vec![];
        objects.files(tree, b"".into(), b"".into(), &mut files)?;
        files.retain(|old| !names.contains(old.path.as_bstr()));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        let deleted = files.into_iter().map(|old| File {
            path: old.path,
            mode: mode_of(old.kind),
            id: old.id,
            content: None,
        });
        let added = File {
            path: version.path.clone(),
            mode: side.mode,
            id: content,
            content: Some(side.content.clone()),
        };
        let changes = renames::changes(objects, deleted.collect(), vec![added]);
        Ok(changes.into_iter().find_map(|(_, _, from)| from))
    };
    let (none, passed, _) = pass(&mut known, &version, all, &source.tips, None, old_name)?;
    let prefix = loaded.prefix.as_bstr();
    follow(known, prefix, none, passed, source, wanted).map(Some)
}

/// The same for the file as it was in a commit.
pub(crate) fn at(
    root: &Path,
    file: &RelPath,
    commit: CommitId,
    large: bool,
    last: Option<Arc<Blame>>,
    wanted: &Weak<()>,
) -> Result<Option<Arc<Blame>>, Error> {
    let Some(stored) = Stored::of(root)? else {
        return Ok(None);
    };
    let mut path = stored.prefix.clone();
    path.extend_from_slice(&bytes_of(file.as_path())?);
    let mut known = Known::new(&stored.objects, cuts(&stored.repo)?);
    let tree = known.commit(commit.0)?.tree;
    let Some(version) = known.version(tree, path.as_bstr())? else {
        return Ok(None);
    };
    let source = Source {
        tips: vec![commit.0],
        content: version.id,
        file: file.clone(),
        ignored: ignored_commits(&stored.repo, &local_config(&stored.repo)?),
    };
    if let Some(last) = last.filter(|last| last.source == source) {
        return Ok(Some(last));
    }
    let text = known.text(version.id)?;
    check_size(text.len() as u64, limit(large))?;
    let passed = vec![(commit.0, version, all_of(&text))];
    let prefix = stored.prefix.as_bstr();
    follow(known, prefix, vec![], passed, source, wanted).map(Some)
}

/// An empty file has no line to look for.
fn all_of(text: &[u8]) -> Vec<Part> {
    let all = Part {
        start: 0,
        here: 0,
        count: text.lines_with_terminator().count(),
    };
    Vec::from_iter((all.count > 0).then_some(all))
}

/// Goes from commit to commit until each line has its own. The ones of `none` are in no commit.
fn follow(
    mut known: Known,
    prefix: &BStr,
    none: Own,
    passed: Passed,
    source: Source,
    wanted: &Weak<()>,
) -> Result<Arc<Blame>, Error> {
    let objects = known.objects;
    // Git skips the ones that are not here, and so does this.
    let ignored = source.ignored.ids.iter();
    let ignored: HashSet<_> = ignored.filter_map(|id| objects.tagged(*id).ok()).collect();
    let mut found: Vec<_> = none.into_iter().map(|own| (own, None)).collect();
    let mut commits = vec![];
    // The newest one comes first, so that most commits get all their lines before their turn.
    let mut queue = BinaryHeap::new();
    let mut waiting: HashMap<ObjectId, Vec<(Version, Vec<Part>)>> = HashMap::new();
    let mut todo = passed;
    loop {
        for (id, version, parts) in todo.drain(..).filter(|(.., parts)| !parts.is_empty()) {
            let date = known.commit(id)?.date;
            let versions = waiting.entry(id).or_insert_with(|| {
                queue.push((date, Reverse(queue.len()), id));
                vec![]
            });
            match versions.iter_mut().find(|(v, _)| v.path == version.path) {
                Some((_, all)) => all.extend(parts),
                None => versions.push((version, parts)),
            }
        }
        let Some((_, _, id)) = queue.pop() else {
            break;
        };
        if wanted.strong_count() == 0 {
            return Err(Error::Other("nobody needs it anymore".into()));
        }
        let commit = known.commit(id)?;
        for (version, parts) in waiting.remove(&id).unwrap_or_default() {
            let old_name = |tree| renamed_from(objects, tree, commit.tree, version.path.as_bstr());
            let ignored = ignored.contains(&id).then_some(wanted);
            let parents = &commit.parents;
            let (own, passed, old) = pass(&mut known, &version, parts, parents, ignored, old_name)?;
            todo.extend(passed);
            if own.is_empty() {
                continue;
            }
            let inside = |path: &BString| {
                let path = path.strip_prefix(prefix.as_bytes())?;
                rel(path.as_bstr()).ok()
            };
            let parsed = Parsed::read(objects, &id)?;
            // Of a parent that a cut left out, only the name of the commit is here.
            let is_cut = commit.parents.is_empty();
            let old = old.or_else(|| is_cut.then(|| version.path.clone()));
            let from = old.as_ref().filter(|old| **old != version.path);
            let before = parsed.parents.first().zip(old.as_ref());
            let blamed = BlamedCommit {
                commit: parsed.listed(CommitId(id)),
                file: inside(&version.path).map(|path| (path, from.and_then(inside))),
                before: before.and_then(|(id, old)| Some((CommitId(*id), inside(old)?))),
            };
            // One with a wrong date may have had its turn before.
            let ix = commits.iter().position(|other| *other == blamed);
            let ix = ix.unwrap_or_else(|| {
                commits.push(blamed);
                commits.len() - 1
            });
            found.extend(own.into_iter().map(|own| (own, Some(ix))));
        }
    }

    found.sort_by_key(|((part, _), _)| part.start);
    let mut runs: Vec<Run> = vec![];
    let mut places = vec![];
    for ((part, old), commit) in found {
        places.push(Place {
            start: part.start,
            old,
        });
        let end = part.start + part.count;
        match runs.last_mut() {
            Some(last) if last.commit == commit => last.lines.end = end,
            _ => runs.push(Run {
                lines: part.start..end,
                commit,
            }),
        }
    }
    Ok(Arc::new(Blame {
        commits,
        runs,
        places,
        source,
    }))
}

/// The lines that no parent has, with the ones that they replaced in the first parent.
type Own = Vec<(Part, Range<usize>)>;

/// The lines that came from a parent, with its commit and its version of the file.
type Passed = Vec<(ObjectId, Version, Vec<Part>)>;

/// Gives to each parent the lines that it also has. Returns the ones that no parent has, the others, and the
/// name of the file in the first parent if it was there. `old_name` looks for the file in the folder of a
/// parent that does not have it with the same name. For a commit to ignore, `ignored` says if someone still
/// waits, and its own lines go to the ones that they are most alike.
fn pass(
    known: &mut Known,
    version: &Version,
    mut parts: Vec<Part>,
    parents: &[ObjectId],
    ignored: Option<&Weak<()>>,
    old_name: impl Fn(ObjectId) -> Result<Option<BString>, Error>,
) -> Result<(Own, Passed, Option<BString>), Error> {
    let trees = parents.iter().map(|id| Ok(known.commit(*id)?.tree));
    let trees: Vec<_> = trees.collect::<Result<_, Error>>()?;
    let mut found: Vec<Option<Version>> = trees.iter().map(|_| None).collect();
    let mut first = None;
    for renamed in [false, true] {
        for (ix, tree) in trees.iter().enumerate() {
            if found[ix].is_some() {
                continue;
            }
            let old = match renamed {
                false => Some(version.path.clone()),
                true => old_name(*tree)?,
            };
            let old = old.map(|path| known.version(*tree, path.as_bstr()));
            let Some(old) = old.transpose()?.flatten() else {
                continue;
            };
            if old.id == version.id {
                return Ok((vec![], vec![(parents[ix], old, parts)], None));
            }
            if ix == 0 {
                first = Some((old.path.clone(), old.id));
            }
            // Another parent with the same content gets the lines.
            if !found.iter().flatten().any(|other| other.id == old.id) {
                found[ix] = Some(old);
            }
        }
    }
    let (mut passed, mut all_changes) = (vec![], vec![]);
    let (mut changes, mut last) = (vec![], usize::MAX);
    for (parent, old) in parents.iter().zip(found) {
        let Some(old) = old.filter(|_| !parts.is_empty()) else {
            continue;
        };
        let new_text = known.text(version.id)?;
        let old_text = known.text(old.id)?;
        let went;
        let new_changes = hunks(&old_text, &new_text);
        (parts, went) = split(&parts, &new_changes);
        if first.as_ref().is_some_and(|(_, id)| *id == old.id) {
            changes = new_changes.clone();
            last = (old_text.lines_with_terminator().count()).saturating_sub(1);
        }
        passed.push((*parent, old, went));
        all_changes.push(new_changes);
    }
    // Only after every parent had the lines that it also has.
    if let Some(wanted) = ignored {
        for ((_, old, went), changes) in passed.iter_mut().zip(&all_changes) {
            if parts.is_empty() {
                break;
            }
            let (new_text, old_text) = (known.text(version.id)?, known.text(old.id)?);
            let more;
            (parts, more) = guess(&parts, changes, &old_text, &new_text, wanted)?;
            went.extend(more);
        }
    }
    let own = parts.into_iter().map(|part| {
        let old = replaced(part.here, &changes, last);
        (part, old)
    });
    Ok((own.collect(), passed, first.map(|(path, _)| path)))
}

/// The lines of the old version that the ones from `here` replaced. When there was none, the one that was in their
/// place, and `last` is the last of all.
fn replaced(here: usize, changes: &[(Range<usize>, Range<usize>)], last: usize) -> Range<usize> {
    let next = changes.partition_point(|(_, new)| new.end <= here);
    let Some((old, new)) = changes.get(next).filter(|(_, new)| new.start <= here) else {
        return here..usize::MAX;
    };
    let end = old.end.max(old.start + 1).min(last + 1);
    (old.start + here - new.start).min(end - 1)..end
}

/// The lines inside the changes, and the other ones with their place in the old version. Each change has the
/// lines of the old version and then the ones of the new.
fn split(parts: &[Part], changes: &[(Range<usize>, Range<usize>)]) -> (Vec<Part>, Vec<Part>) {
    let (mut stay, mut went) = (vec![], vec![]);
    for part in parts {
        let mut done = 0;
        while done < part.count {
            let (here, left) = (part.here + done, part.count - done);
            let next = changes.partition_point(|(_, new)| new.end <= here);
            let mut one = Part {
                start: part.start + done,
                here,
                count: left,
            };
            match changes.get(next) {
                Some((_, new)) if new.start <= here => {
                    one.count = left.min(new.end - here);
                    stay.push(one);
                }
                change => {
                    let until = change.map_or(usize::MAX, |(_, new)| new.start);
                    one.count = left.min(until - here);
                    if let Some((old, new)) = next.checked_sub(1).map(|ix| &changes[ix]) {
                        one.here = here - new.end + old.end;
                    }
                    went.push(one);
                }
            }
            done += one.count;
        }
    }
    (stay, went)
}

/// The lines that no older one became, and the other ones with their place in the old version. All of them are
/// inside the changes.
fn guess(
    parts: &[Part],
    changes: &[(Range<usize>, Range<usize>)],
    old_text: &[u8],
    new_text: &[u8],
    wanted: &Weak<()>,
) -> Result<(Vec<Part>, Vec<Part>), Error> {
    let lines: Vec<_> = new_text.lines_with_terminator().collect();
    let mut older = Older::new(old_text.lines_with_terminator());
    let end = parts.iter().map(|part| part.here + part.count).max();
    let needed = changes.iter().filter(|(_, new)| Some(new.start) < end);
    let mut places = HashMap::new();
    for (old, new) in needed {
        let found = older.of_change(old.clone(), new.start, &lines[new.clone()], wanted)?;
        places.extend(new.clone().zip(found));
    }
    let (mut stay, mut went) = (vec![], vec![]);
    for part in parts {
        for done in 0..part.count {
            let (start, new) = (part.start + done, part.here + done);
            let old = places.get(&new).copied().flatten();
            let (list, here) = match old {
                Some(old) => (&mut went, old),
                None => (&mut stay, new),
            };
            match list.last_mut() {
                Some(Part {
                    start: s,
                    here: h,
                    count,
                }) if (*s + *count, *h + *count) == (start, here) => *count += 1,
                _ => list.push(Part {
                    start,
                    here,
                    count: 1,
                }),
            }
        }
    }
    Ok((stay, went))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_go_to_their_place_in_the_old_version() {
        let part = |start, here, count| Part { start, here, count };
        let plain = |parts: Vec<Part>| -> Vec<_> {
            let parts = parts.iter().map(|p| (p.start, p.here, p.count));
            parts.collect()
        };
        // Two lines went away before the fourth, and the sixth and the seventh are new.
        let changes = [(3..5, 3..3), (7..7, 5..7)];
        let (stay, went) = split(&[part(10, 0, 9), part(30, 6, 2)], &changes);
        assert_eq!(plain(stay), [(15, 5, 2), (36 - 6, 6, 1)]);
        assert_eq!(
            plain(went),
            [(10, 0, 3), (13, 5, 2), (17, 7, 2), (31, 7, 1)]
        );
    }
}
