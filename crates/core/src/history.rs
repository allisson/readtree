//! The commits of a branch, what each one changed, and what two branches have of their own (docs/spec.md,
//! sections 4.6 and 4.7).

use crate::Error;
use crate::git::{
    Branch, Repo, branch_commit, bytes_of, find, hash_kind, head_commit, local_config, read,
};
use crate::objects::Objects;
use crate::path::RelPath;
use crate::renames::{self, File};
use crate::status::{ChangeKind, mode_of, prefix_of, rel};
use gix::ObjectId;
use gix::bstr::{BStr, BString, ByteSlice};
use gix::index::entry::Mode;
use gix::objs::tree::EntryKind;
use gix::objs::{CommitRefIter, Kind};
use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fmt;
use std::path::Path;

/// How many commits come at a time.
const PAGE: usize = 100;

/// In a folder that rarely changes, or with a text that few commits have, this many commits may go by before the first one that counts. Then the
/// answer comes with what there is, so that nobody waits for all of them to stop the work.
const MAX_LOOKED: usize = 5_000;

/// A commit may have a date before the one of its parent, so the search for what two branches have in common goes
/// on for this many commits after the last one that seems to matter. Git goes on for five.
///
/// shortcut: with more of them in a row with wrong dates, a comparison may show commits that both branches
/// have. Use the numbers in the commit graph of Git if someone has such a repository.
const MAX_FURTHER: usize = 100;

/// With fewer characters, a word such as `add` would also find commits that have nothing to do with it.
const MIN_HASH: usize = 4;

/// Longer than anyone writes. A message is as untrusted as the rest of the project.
const MAX_SUBJECT: usize = 300;
const MAX_MESSAGE: usize = 100_000;

/// The name of a commit. It comes only from the lists of the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommitId(pub(crate) ObjectId);

impl CommitId {
    /// All of its hash.
    pub fn whole(&self) -> String {
        self.0.to_string()
    }
}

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
    /// In the history of a file, its name in this commit. `None` when it was outside the project.
    pub file: Option<RelPath>,
}

/// A file that is not the same in two commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    pub kind: ChangeKind,
    pub path: RelPath,
    /// The old name of one that is [`ChangeKind::Renamed`].
    pub from: Option<RelPath>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDetails {
    pub message: String,
    /// It joins branches, and `files` compares it with the first one.
    pub is_merge: bool,
    /// The ones inside the project, by path.
    pub files: Vec<ChangedFile>,
}

/// Where a branch left another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fork {
    /// The last commit that both have or, when they have none, the last one of the other branch.
    pub from: CommitId,
    /// The last commit of the branch.
    pub to: CommitId,
    /// They have a commit in common.
    pub is_related: bool,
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
    /// The last commit of the other branch, in a comparison.
    base: Option<ObjectId>,
    /// The commits that lead to `base`, as far as they matter. `None` until the first page.
    excluded: Option<HashSet<ObjectId>>,
    /// Only the commits with this text come. In lower case, and empty for all of them.
    text: String,
    /// Only the commits that changed this file come. From the root of the repository.
    file: Option<BString>,
    /// The names that it has in each commit of `todo`. They are more than one when the commits that came after
    /// do not agree, and then any of them counts.
    names: HashMap<ObjectId, Vec<BString>>,
    /// Only in a comparison, after the first page, when the branch has something of its own.
    pub fork: Option<Fork>,
    /// The project is a folder of a larger repository, and only the commits that changed it are here.
    pub is_part: bool,
}

/// Both lead to the same commits, however many were read.
impl PartialEq for History {
    fn eq(&self, other: &Self) -> bool {
        (self.tip, self.base, &self.file, &self.cuts)
            == (other.tip, other.base, &other.file, &other.cuts)
    }
}

impl History {
    pub fn is_done(&self) -> bool {
        self.todo.is_empty()
    }

    /// Only the commits that are not in another branch are here.
    pub fn is_comparison(&self) -> bool {
        self.base.is_some()
    }

    /// Only the commits that changed one file are here.
    pub fn is_of_file(&self) -> bool {
        self.file.is_some()
    }

    /// From here on, only the commits with this text in the message, in the name of the author or, when it may
    /// be one, at the start of the hash.
    pub fn find(&mut self, text: &str) {
        self.text = text.trim().to_lowercase();
    }

    fn is_wanted(&self, id: &ObjectId, commit: &Parsed) -> bool {
        let text = &self.text;
        let has = |place: &str| place.to_lowercase().contains(text);
        text.is_empty()
            || has(&commit.message)
            || has(&commit.author)
            || is_hash(text) && id.to_string().starts_with(text)
    }

    fn is_excluded(&self, id: &ObjectId) -> bool {
        self.excluded.as_ref().is_some_and(|all| all.contains(id))
    }

    /// Leaves out what the other branch has.
    fn compare(&mut self, objects: &Objects) -> Result<(), Error> {
        let (Some(base), Some(tip), None) = (self.base, self.tip, &self.excluded) else {
            return Ok(());
        };
        let (excluded, common) = part(objects, &self.cuts, base, tip)?;
        if excluded.contains(&tip) {
            self.todo.clear();
        } else {
            self.fork = Some(Fork {
                from: CommitId(common.unwrap_or(base)),
                to: CommitId(tip),
                is_related: common.is_some(),
            });
        }
        self.excluded = Some(excluded);
        Ok(())
    }

    /// shortcut: a commit that had its turn before one that came after it, because of a wrong date, does not get
    /// the names of that one. Go back to it if someone has such a repository.
    fn add(&mut self, id: ObjectId, names: Vec<BString>, objects: &Objects) {
        if let Some(known) = self.names.get_mut(&id) {
            for name in names {
                if !known.contains(&name) {
                    known.push(name);
                }
            }
        } else if !self.is_excluded(&id) && self.seen.insert(id) {
            if !names.is_empty() {
                self.names.insert(id, names);
            }
            // One that cannot be read comes last, so that it does not hide the others.
            let date = Parsed::read(objects, &id).map_or(i64::MIN, |c| c.committed);
            self.todo.push((date, Reverse(self.seen.len()), id));
        }
    }
}

/// What Git keeps of the repository of a project.
pub(crate) struct Stored {
    pub repo: Repo,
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

    /// The first one. The first commit has none, and neither does one where a shallow clone was cut.
    pub fn parent_of(&self, commit: CommitId) -> Result<Option<CommitId>, Error> {
        let commit = Parsed::of(&self.objects, &commit.0, &cuts(&self.repo)?)?;
        Ok(commit.parents.first().copied().map(CommitId))
    }

    pub fn trees_between(
        &self,
        from: CommitId,
        to: CommitId,
    ) -> Result<(Option<ObjectId>, ObjectId), Error> {
        let tree = |commit: CommitId| self.objects.tree_of(&commit.0);
        Ok((Some(tree(from)?), tree(to)?))
    }

    /// By path, only the ones inside the project.
    fn files(&self, (old, new): (Option<ObjectId>, ObjectId)) -> Result<Vec<ChangedFile>, Error> {
        let prefix = self.prefix.as_bstr();
        let mut changes = self.objects.changed(old, new, prefix)?;
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        let inside = |path: &BString| {
            let inside = path.strip_prefix(prefix.as_bytes());
            rel(inside.unwrap_or(path).as_bstr())
        };
        let (mut files, mut deleted, mut added) = (vec![], vec![], vec![]);
        for change in changes {
            let file = |side| file_of(&change.path, side);
            let (old, new) = match (change.old, change.new) {
                (Some(old), Some(new)) => (mode_of(old.0), mode_of(new.0)),
                (old, new) => {
                    deleted.extend(old.map(file));
                    added.extend(new.map(file));
                    continue;
                }
            };
            let differs = |mode| (old == mode) != (new == mode);
            let kind = match differs(Mode::SYMLINK) || differs(Mode::COMMIT) {
                true => ChangeKind::Type,
                false => ChangeKind::Modified,
            };
            files.push((change.path, kind, None));
        }
        files.extend(renames::changes(&self.objects, deleted, added));
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let files = files.into_iter().map(|(path, kind, from)| {
            Ok(ChangedFile {
                kind,
                path: inside(&path)?,
                from: from.as_ref().map(inside).transpose()?,
            })
        });
        files.collect()
    }
}

fn file_of(path: &BString, (kind, id): (EntryKind, ObjectId)) -> File {
    File {
        path: path.clone(),
        mode: mode_of(kind),
        id,
        content: None,
    }
}

/// The name in the old folder of a file that only the new one has, or `None` if it is a new file.
pub(crate) fn renamed_from(
    objects: &Objects,
    old: ObjectId,
    new: ObjectId,
    path: &BStr,
) -> Result<Option<BString>, Error> {
    let mut changes = objects.changed(Some(old), new, b"".into())?;
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    let (mut deleted, mut added) = (vec![], vec![]);
    for change in changes {
        match (change.old, change.new) {
            (Some(old), None) => deleted.push(file_of(&change.path, old)),
            // Only this one, as `git blame` does. Another file may also look like the same old one.
            (None, Some(new)) if change.path == path => added.push(file_of(&change.path, new)),
            _ => {}
        }
    }
    let changes = renames::changes(objects, deleted, added);
    Ok(changes.into_iter().find_map(|(_, _, from)| from))
}

/// Where a shallow clone was cut. The parents of these commits are not on this computer.
pub(crate) fn cuts(repo: &Repo) -> Result<HashSet<ObjectId>, Error> {
    let file = read(&repo.common_dir.join("shallow"))?.unwrap_or_default();
    let ids = file.lines().filter_map(|l| ObjectId::from_hex(l).ok());
    Ok(ids.collect())
}

pub(crate) struct Parsed {
    pub tree: ObjectId,
    pub parents: Vec<ObjectId>,
    author: String,
    date: String,
    /// In seconds.
    pub committed: i64,
    message: String,
}

impl Parsed {
    /// shortcut: a message in another encoding than UTF-8 shows some wrong letters. Read the `encoding` of
    /// the commit if someone has such a repository.
    pub fn read(objects: &Objects, id: &ObjectId) -> Result<Self, Error> {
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
    pub fn of(objects: &Objects, id: &ObjectId, cuts: &HashSet<ObjectId>) -> Result<Self, Error> {
        let mut commit = Self::read(objects, id)?;
        if cuts.contains(id) {
            commit.parents.clear();
        }
        Ok(commit)
    }

    /// As the lists show it.
    pub fn listed(&self, id: CommitId) -> Commit {
        let subject = self.message.split("\n\n").next().unwrap_or_default();
        Commit {
            id,
            subject: line(subject.into(), MAX_SUBJECT),
            author: self.author.clone(),
            date: self.date.clone(),
            file: None,
        }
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

/// A commit on the way from two branches to the first ones.
struct Walked {
    date: i64,
    parents: Vec<ObjectId>,
    /// [`BASE`], [`TIP`] and [`BEFORE`].
    marks: u8,
    is_waiting: bool,
}

/// It leads to the last commit of the other branch.
const BASE: u8 = 1;
/// It leads to the last commit of the branch.
const TIP: u8 = 2;
/// It comes before a commit that both have.
const BEFORE: u8 = 4;

/// The commits that lead to `base`, as far as `tip` needs them, and the last one that both have. When there is
/// more than one, it is the newest, like in `git diff base...tip`.
fn part(
    objects: &Objects,
    cuts: &HashSet<ObjectId>,
    base: ObjectId,
    tip: ObjectId,
) -> Result<(HashSet<ObjectId>, Option<ObjectId>), Error> {
    let matters = |marks: u8| marks != BASE | TIP | BEFORE;
    let mut all: HashMap<ObjectId, Walked> = HashMap::new();
    let mut queue = BinaryHeap::new();
    let mut count = 0;
    // How many in the queue may still be the last one in common, or lead to only one of the two.
    let mut waiting = 0;
    let mut oldest = i64::MAX;
    let mut further = 0;
    let mut common = vec![];
    let mut found = vec![(base, BASE), (tip, TIP)];
    loop {
        for (id, marks) in found.drain(..) {
            if let Entry::Vacant(place) = all.entry(id) {
                let commit = Parsed::of(objects, &id, cuts)?;
                let walked = Walked {
                    date: commit.committed,
                    parents: commit.parents,
                    marks: 0,
                    is_waiting: false,
                };
                place.insert(walked);
            }
            let walked = all.get_mut(&id).unwrap();
            if walked.marks | marks == walked.marks {
                continue;
            }
            if walked.is_waiting && matters(walked.marks) {
                waiting -= 1;
            }
            walked.marks |= marks;
            if matters(walked.marks) {
                waiting += 1;
            }
            if !walked.is_waiting {
                walked.is_waiting = true;
                count += 1;
                queue.push((walked.date, Reverse(count), id));
            }
        }
        let is_over = |date| waiting == 0 && date < oldest;
        match queue.peek() {
            Some((date, ..)) if is_over(*date) => further += 1,
            _ => further = 0,
        }
        if further > MAX_FURTHER {
            break;
        }
        let Some((date, _, id)) = queue.pop() else {
            break;
        };
        let walked = all.get_mut(&id).unwrap();
        walked.is_waiting = false;
        let mut marks = walked.marks;
        if matters(marks) {
            waiting -= 1;
            oldest = oldest.min(date);
        }
        if marks == BASE | TIP {
            common.push((date, id));
            marks |= BEFORE;
        }
        found.extend(walked.parents.iter().map(|parent| (*parent, marks)));
    }
    common.retain(|(_, id)| all[id].marks & BEFORE == 0);
    // The first one of the newest.
    let common = common.into_iter().rev().max_by_key(|(date, _)| *date);
    let excluded = all.into_iter().filter(|(_, w)| w.marks & BASE != 0);
    Ok((excluded.map(|(id, _)| id).collect(), common.map(|c| c.1)))
}

/// Where the reading starts. `None` without Git.
pub(crate) fn start(
    root: &Path,
    branch: Option<&Branch>,
    base: Option<&Branch>,
    file: Option<&RelPath>,
) -> Result<Option<History>, Error> {
    let Some(stored) = Stored::of(root)? else {
        return Ok(None);
    };
    let file = file.map(|file| {
        let mut path = stored.prefix.clone();
        path.extend_from_slice(&bytes_of(file.as_path())?);
        Ok::<_, Error>(path)
    });
    let file = file.transpose()?;
    let mut history = History {
        tip: match branch {
            Some(branch) => Some(branch_commit(&stored.repo, &stored.objects, branch)?),
            None => head_commit(&stored.repo)?,
        },
        base: (base.map(|base| branch_commit(&stored.repo, &stored.objects, base))).transpose()?,
        excluded: None,
        text: String::new(),
        fork: None,
        cuts: cuts(&stored.repo)?,
        todo: BinaryHeap::new(),
        seen: HashSet::new(),
        names: HashMap::new(),
        // A file may have been outside the folder.
        is_part: !stored.prefix.is_empty() && file.is_none(),
        file,
    };
    if let Some(tip) = history.tip {
        let names = Vec::from_iter(history.file.clone());
        history.add(tip, names, &stored.objects);
    }
    Ok(Some(history))
}

/// The commits whose hash starts with `text`, to choose in place of a branch, also the ones that no branch leads to.
/// None when it is not the start of a hash.
pub(crate) fn commits_like(root: &Path, text: &str) -> Result<Vec<(Branch, Commit)>, Error> {
    if !is_hash(text) {
        return Ok(vec![]);
    }
    let Some(stored) = Stored::of(root)? else {
        return Ok(vec![]);
    };
    let found = stored.objects.commits_like(&text.to_lowercase())?;
    let read = |id| {
        let commit = Parsed::read(&stored.objects, &id).ok()?;
        Some((Branch::of_commit(id), commit.listed(CommitId(id))))
    };
    Ok(found.into_iter().filter_map(read).collect())
}

fn is_hash(text: &str) -> bool {
    text.len() >= MIN_HASH && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The next commits, in the order of `git log`. There may be none and still be more to read. An error comes
/// alone, after the commits before it.
pub(crate) fn next(root: &Path, history: &mut History) -> Result<Vec<Commit>, Error> {
    let stored = Stored::of(root)?.ok_or(Error::NotFound)?;
    history.compare(&stored.objects)?;
    let mut found = vec![];
    for _ in 0..MAX_LOOKED {
        let Some(&(_, _, id)) = history.todo.peek() else {
            break;
        };
        let looked = match history.names.get(&id) {
            Some(names) => follow(&stored, &id, history, names),
            None => look(&stored, &id, history),
        };
        let (commit, parents, change) = match looked {
            Err(_) if !found.is_empty() => break,
            looked => looked?,
        };
        history.todo.pop();
        history.names.remove(&id);
        for (parent, names) in parents {
            history.add(parent, names, &stored.objects);
        }
        if let Some(name) = change.filter(|_| history.is_wanted(&id, &commit)) {
            let inside = name.strip_prefix(stored.prefix.as_bytes());
            found.push(Commit {
                file: inside.and_then(|path| rel(path.as_bstr()).ok()),
                ..commit.listed(CommitId(id))
            });
            if found.len() == PAGE {
                break;
            }
        }
    }
    Ok(found)
}

/// The commit, the parents to go on from with the names of the file in each one, and what counts in it: the file
/// that it changed, or an empty name without one. `None` if it does not count.
type Looked = (Parsed, Vec<(ObjectId, Vec<BString>)>, Option<BString>);

/// Whether a commit changed the project. In a folder of a larger repository, it follows the rule of Git: when
/// one side of a merge has the same folder, the other sides did not matter. In a comparison, the sides that only
/// the other branch has do not decide, unless they are all.
fn look(stored: &Stored, id: &ObjectId, history: &History) -> Result<Looked, Error> {
    let commit = Parsed::of(&stored.objects, id, &history.cuts)?;
    let parents = commit.parents.iter().map(|parent| (*parent, vec![]));
    let parents = parents.collect();
    if stored.prefix.is_empty() {
        return Ok((commit, parents, Some(BString::default())));
    }
    let folder = |tree| stored.objects.at(tree, stored.prefix.as_bstr());
    let now = folder(commit.tree)?;
    let mut counts = commit.parents.is_empty() && now.is_some();
    for parent in &commit.parents {
        let decides = !history.is_excluded(parent) || history.base == Some(*parent);
        let is_same = folder(stored.objects.tree_of(parent)?)? == now;
        if decides && is_same {
            let parent = (*parent, vec![]);
            return Ok((commit, vec![parent], None));
        }
        counts |= decides || !is_same;
    }
    Ok((commit, parents, counts.then(BString::default)))
}

/// Whether a commit changed a file, and the name of the file in each parent. As in `git log --follow`, every
/// side of a merge counts, and the merge itself does not.
fn follow(
    stored: &Stored,
    id: &ObjectId,
    history: &History,
    names: &[BString],
) -> Result<Looked, Error> {
    let objects = &stored.objects;
    let commit = Parsed::of(objects, id, &history.cuts)?;
    let file = |tree, name: &BString| {
        let found = objects.at(tree, name.as_bstr())?;
        Ok::<_, Error>(found.filter(|(kind, _)| *kind != EntryKind::Tree))
    };
    let mut change = None;
    if commit.parents.is_empty() {
        for name in names {
            if change.is_none() && file(commit.tree, name)?.is_some() {
                change = Some(name.clone());
            }
        }
    }
    let mut parents = vec![];
    for parent in &commit.parents {
        let tree = objects.tree_of(parent)?;
        let mut old_names = vec![];
        for name in names {
            let mut from = None;
            // Most commits do not change its folder.
            if !objects.is_same(tree, commit.tree, name.as_bstr())? {
                let (old, now) = (file(tree, name)?, file(commit.tree, name)?);
                if old != now && commit.parents.len() == 1 {
                    change.get_or_insert_with(|| name.clone());
                }
                if old.is_none() && now.is_some() {
                    from = renamed_from(objects, tree, commit.tree, name.as_bstr())?;
                }
            }
            let old_name = from.unwrap_or_else(|| name.clone());
            if !old_names.contains(&old_name) {
                old_names.push(old_name);
            }
        }
        parents.push((*parent, old_names));
    }
    Ok((commit, parents, change))
}

pub(crate) fn details(root: &Path, id: CommitId) -> Result<CommitDetails, Error> {
    let stored = Stored::of(root)?.ok_or(Error::NotFound)?;
    let commit = Parsed::of(&stored.objects, &id.0, &cuts(&stored.repo)?)?;
    Ok(CommitDetails {
        files: stored.files(stored.trees_of(id)?)?,
        is_merge: commit.parents.len() > 1,
        message: commit.message,
    })
}

pub(crate) fn changed_files(
    root: &Path,
    from: CommitId,
    to: CommitId,
) -> Result<Vec<ChangedFile>, Error> {
    let stored = Stored::of(root)?.ok_or(Error::NotFound)?;
    stored.files(stored.trees_between(from, to)?)
}
