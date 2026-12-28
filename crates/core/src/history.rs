//! The commits that lead to the current one, and what each one changed (docs/spec.md, section 4.6).

use crate::Error;
use crate::git::{Repo, find, hash_kind, head_commit, local_config, read};
use crate::objects::Objects;
use crate::path::RelPath;
use crate::status::{ChangeKind, prefix_of, rel};
use gix::ObjectId;
use gix::bstr::{BStr, BString, ByteSlice};
use gix::objs::tree::EntryKind;
use gix::objs::{CommitRefIter, Kind};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::fmt;
use std::path::Path;

/// How many commits come at a time.
const PAGE: usize = 100;

/// In a folder that rarely changes, this many commits may go by before the first one that counts. Then the
/// answer comes with what there is, so that nobody waits for all of them to stop the work.
const MAX_LOOKED: usize = 5_000;

/// Longer than anyone writes. A message is as untrusted as the rest of the project.
const MAX_SUBJECT: usize = 300;
const MAX_MESSAGE: usize = 100_000;

/// The name of a commit. It comes only from the lists of the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommitId(pub(crate) ObjectId);

/// The start of its hash.
impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.to_hex_with_len(7))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: CommitId,
    /// The first paragraph of the message, in one line.
    pub subject: String,
    pub author: String,
    /// When the author wrote it, such as `2026-12-27 10:30:00 -0300`, in the time zone of the author.
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDetails {
    pub message: String,
    /// It joins branches, and `files` compares it with the first one.
    pub is_merge: bool,
    /// The ones inside the project, by path.
    pub files: Vec<(ChangeKind, RelPath)>,
}

/// How far the reading of the commits went. It keeps no file open, because on Windows that would stop Git
/// from deleting its old packs.
#[derive(Clone, Debug)]
pub struct History {
    tip: Option<ObjectId>,
    cuts: HashSet<ObjectId>,
    /// The newest one comes first. Between two with the same date, the first that was found.
    todo: BinaryHeap<(i64, Reverse<usize>, ObjectId)>,
    seen: HashSet<ObjectId>,
    /// The project is a folder of a larger repository, and only the commits that changed it are here.
    pub is_part: bool,
}

/// Both lead to the same commits, however many were read.
impl PartialEq for History {
    fn eq(&self, other: &Self) -> bool {
        (self.tip, &self.cuts) == (other.tip, &other.cuts)
    }
}

impl History {
    pub fn is_done(&self) -> bool {
        self.todo.is_empty()
    }

    fn add(&mut self, id: ObjectId, objects: &Objects) {
        if self.seen.insert(id) {
            // One that cannot be read comes last, so that it does not hide the others.
            let date = Parsed::read(objects, &id).map_or(i64::MIN, |c| c.committed);
            self.todo.push((date, Reverse(self.seen.len()), id));
        }
    }
}

/// What Git keeps of the repository of a project.
pub(crate) struct Stored {
    repo: Repo,
    pub objects: Objects,
    /// Where the project is in the repository. Empty, or ends with `/`.
    pub prefix: BString,
}

impl Stored {
    /// `None` without Git.
    pub fn of(root: &Path) -> Result<Option<Self>, Error> {
        let Some(repo) = find(root)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            objects: Objects::open(&repo, hash_kind(&local_config(&repo)?))?,
            prefix: prefix_of(root, &repo)?,
            repo,
        }))
    }

    /// The folders that a commit and its first parent recorded. The first commit has no parent.
    pub fn trees_of(&self, commit: CommitId) -> Result<(Option<ObjectId>, ObjectId), Error> {
        let commit = Parsed::of(&self.objects, &commit.0, &cuts(&self.repo)?)?;
        let parent = commit.parents.first();
        let old = parent.map(|parent| self.objects.tree_of(parent));
        Ok((old.transpose()?, commit.tree))
    }
}

/// Where a shallow clone was cut. The parents of these commits are not on this computer.
fn cuts(repo: &Repo) -> Result<HashSet<ObjectId>, Error> {
    let file = read(&repo.common_dir.join("shallow"))?.unwrap_or_default();
    let ids = file.lines().filter_map(|l| ObjectId::from_hex(l).ok());
    Ok(ids.collect())
}

struct Parsed {
    tree: ObjectId,
    parents: Vec<ObjectId>,
    author: String,
    date: String,
    /// In seconds.
    committed: i64,
    message: String,
}

impl Parsed {
    /// shortcut: a message in another encoding than UTF-8 shows some wrong letters. Read the `encoding` of
    /// the commit if someone has such a repository.
    fn read(objects: &Objects, id: &ObjectId) -> Result<Self, Error> {
        let mut buffer = vec![];
        let bytes = objects.read(id, Kind::Commit, &mut buffer)?;
        let commit = || CommitRefIter::from_bytes(bytes, id.kind());
        let author = commit().author().ok();
        let date = author.and_then(|a| a.time().ok());
        let date = date.and_then(|d| d.format(gix::date::time::format::ISO8601).ok());
        let message = commit().message().unwrap_or_default();
        Ok(Self {
            tree: (commit().tree_id()).map_err(|e| Error::Other(e.to_string()))?,
            parents: commit().parent_ids().collect(),
            author: author.map_or(String::new(), |a| line(a.name, MAX_SUBJECT)),
            date: date.unwrap_or_default(),
            committed: commit().committer().map_or(0, |c| c.seconds()),
            message: cut(message.trim().as_bstr(), MAX_MESSAGE),
        })
    }

    /// Without the parents that are not here because of a cut.
    fn of(objects: &Objects, id: &ObjectId, cuts: &HashSet<ObjectId>) -> Result<Self, Error> {
        let mut commit = Self::read(objects, id)?;
        if cuts.contains(id) {
            commit.parents.clear();
        }
        Ok(commit)
    }
}

fn cut(text: &BStr, max: usize) -> String {
    text.to_str_lossy().chars().take(max).collect()
}

/// In one line.
fn line(text: &BStr, max: usize) -> String {
    let text = cut(text, max);
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// Where the reading starts. `None` without Git.
pub(crate) fn start(root: &Path) -> Result<Option<History>, Error> {
    let Some(stored) = Stored::of(root)? else {
        return Ok(None);
    };
    let mut history = History {
        tip: head_commit(&stored.repo)?,
        cuts: cuts(&stored.repo)?,
        todo: BinaryHeap::new(),
        seen: HashSet::new(),
        is_part: !stored.prefix.is_empty(),
    };
    if let Some(tip) = history.tip {
        history.add(tip, &stored.objects);
    }
    Ok(Some(history))
}

/// The next commits, in the order of `git log`. There may be none and still be more to read. An error comes
/// alone, after the commits before it.
pub(crate) fn next(root: &Path, history: &mut History) -> Result<Vec<Commit>, Error> {
    let stored = Stored::of(root)?.ok_or(Error::NotFound)?;
    let mut found = vec![];
    for _ in 0..MAX_LOOKED {
        let Some(&(_, _, id)) = history.todo.peek() else {
            break;
        };
        let looked = look(&stored, &id, &history.cuts);
        let (commit, parents, counts) = match looked {
            Err(_) if !found.is_empty() => break,
            looked => looked?,
        };
        history.todo.pop();
        for parent in parents {
            history.add(parent, &stored.objects);
        }
        if counts {
            let subject = commit.message.split("\n\n").next().unwrap_or_default();
            found.push(Commit {
                id: CommitId(id),
                subject: line(subject.into(), MAX_SUBJECT),
                author: commit.author,
                date: commit.date,
            });
            if found.len() == PAGE {
                break;
            }
        }
    }
    Ok(found)
}

/// The commit, the parents to go on from, and whether it changed the project. In a folder of a larger
/// repository, it follows the rule of Git: when one side of a merge has the same folder, the other sides did
/// not matter.
fn look(
    stored: &Stored,
    id: &ObjectId,
    cuts: &HashSet<ObjectId>,
) -> Result<(Parsed, Vec<ObjectId>, bool), Error> {
    let commit = Parsed::of(&stored.objects, id, cuts)?;
    let parents = commit.parents.clone();
    if stored.prefix.is_empty() {
        return Ok((commit, parents, true));
    }
    let folder = |tree| stored.objects.at(tree, stored.prefix.as_bstr());
    let now = folder(commit.tree)?;
    for parent in &parents {
        if folder(stored.objects.tree_of(parent)?)? == now {
            return Ok((commit, vec![*parent], false));
        }
    }
    let counts = now.is_some() || !parents.is_empty();
    Ok((commit, parents, counts))
}

pub(crate) fn details(root: &Path, id: CommitId) -> Result<CommitDetails, Error> {
    let stored = Stored::of(root)?.ok_or(Error::NotFound)?;
    let commit = Parsed::of(&stored.objects, &id.0, &cuts(&stored.repo)?)?;
    let (old, new) = stored.trees_of(id)?;
    let prefix = stored.prefix.as_bstr();
    let mut changes = stored.objects.changed(old, new, prefix)?;
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let files = changes.into_iter().map(|change| {
        let is = |kind| (change.old == Some(kind), change.new == Some(kind));
        let differs = |(old, new)| old != new;
        let kind = match (change.old, change.new) {
            (None, _) => ChangeKind::Added,
            (_, None) => ChangeKind::Deleted,
            _ if differs(is(EntryKind::Link)) || differs(is(EntryKind::Commit)) => ChangeKind::Type,
            _ => ChangeKind::Modified,
        };
        let inside = change.path.strip_prefix(prefix.as_bytes());
        Ok((kind, rel(inside.unwrap_or(&change.path).as_bstr())?))
    });
    Ok(CommitDetails {
        files: files.collect::<Result<_, Error>>()?,
        is_merge: commit.parents.len() > 1,
        message: commit.message,
    })
}
