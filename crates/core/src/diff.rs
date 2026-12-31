//! The lines that changed in one file (docs/spec.md, section 4.4, G5).

use crate::git::{Opened, bytes_of, hash_kind, head_commit, repo_at};
use crate::history::{CommitId, Stored};
use crate::path::RelPath;
use crate::read::{check_size, decode, limit, starts_binary};
use crate::renames::File;
use crate::status::{Compare, Group, Loaded, Setup, has_folder, is_missing, mode_of, rel};
use crate::{Error, objects::Objects};
use gix::ObjectId;
use gix::bstr::{BStr, ByteSlice};
use gix::index::entry::{Flags, Mode};
use gix::index::fs::Metadata;
use gix::objs::Kind;
use gix_imara_diff::{
    Algorithm, Diff, IndentHeuristic, IndentLevel, InternedInput, SliderHeuristic, Token,
    sources::{byte_lines, lines},
};
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::Path;

/// Up to this size, the patch has the whole file, so that the person can show the unchanged lines.
const MAX_WHOLE_BYTES: usize = 5 * 1024 * 1024;

/// How many unchanged lines come around each change in a larger file: the most that the settings ask for,
/// other than the whole file.
const CONTEXT: u32 = 10;

/// Over this many added and removed lines, the person has to agree first (docs/spec.md, section 6).
const MAX_CHANGED_LINES: u32 = 5_000;

/// Which two versions of a file to compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Versions {
    /// The ones of a local change.
    Local(Group),
    /// The one of a commit, and the one before it.
    Commit(CommitId),
    /// The ones of two commits.
    Between(CommitId, CommitId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    /// In the unified format. It has no `@@` when no line changed.
    pub patch: String,
    /// The type and the permission, as Git writes them. `None` when the file did not exist.
    pub old_mode: Option<u32>,
    /// `None` when the file does not exist anymore.
    pub new_mode: Option<u32>,
    /// Then the patch has no lines.
    pub not_text: Option<NotText>,
    /// The name of the old version, when it is another one.
    pub from: Option<RelPath>,
    /// The commit that has the new version or, for a deleted file, the last one. [`text_at`] reads it.
    /// `None` for a local change, a symbolic link and a submodule.
    pub commit: Option<CommitId>,
    /// The patch has only the lines around each change, because of the size of the file.
    pub is_part: bool,
    /// The two versions are not the same, and the patch has no lines because it ignores spaces.
    pub only_spaces: bool,
}

/// A version that changed cannot be shown as text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotText {
    /// [`Error::Binary`] or [`Error::UnsupportedEncoding`].
    pub why: Error,
    /// In bytes, as Git keeps the file. `None` when it did not exist.
    pub old_size: Option<u64>,
    /// `None` when the file does not exist anymore.
    pub new_size: Option<u64>,
}

/// One version of the file.
pub(crate) struct Side {
    pub mode: Mode,
    size: u64,
    /// All of it, except in a large binary file, which has one zero here.
    pub content: Vec<u8>,
}

impl Side {
    fn whole(mode: Mode, content: Vec<u8>) -> Self {
        let size = content.len() as u64;
        Self {
            mode,
            size,
            content,
        }
    }

    /// Not a symbolic link, nor a submodule.
    fn is_file(&self) -> bool {
        self.mode != Mode::SYMLINK && self.mode != Mode::COMMIT
    }

    /// A large binary file has no content to compare.
    fn is_same(&self, other: &Self) -> bool {
        self.size == self.content.len() as u64 && self.content == other.content
    }
}

pub(crate) fn diff(
    root: &Path,
    which: Versions,
    file: &RelPath,
    from: Option<&RelPath>,
    large: bool,
    ignore_spaces: bool,
) -> Result<FileDiff, Error> {
    let get = |file: &RelPath| match which {
        Versions::Local(group) => versions(root, group, file, limit(large)),
        Versions::Commit(commit) => in_trees(root, |s| s.trees_of(commit), file, limit(large)),
        Versions::Between(from, to) => {
            in_trees(root, |s| s.trees_between(from, to), file, limit(large))
        }
    };
    let (mut old, new) = get(file)?;
    // The repository may have changed since the list said that it has another name.
    let mut from = from.filter(|_| old.is_none() && new.is_some());
    if let Some(name) = from {
        match get(name)? {
            (Some(side), None) => old = Some(side),
            _ => from = None,
        }
    }
    if old.is_none() && new.is_none() {
        return Err(Error::NotFound);
    }
    let mode = |side: &Option<Side>| side.as_ref().map(|side| side.mode.bits());
    let (old_mode, new_mode) = (mode(&old), mode(&new));
    let commit = match which {
        _ if !new.as_ref().or(old.as_ref()).is_some_and(Side::is_file) => None,
        Versions::Local(_) => None,
        Versions::Commit(commit) if new.is_some() => Some(commit),
        Versions::Commit(commit) => stored(root)?.parent_of(commit)?,
        Versions::Between(from, to) => Some(if new.is_some() { to } else { from }),
    };
    let size = |side: &Option<Side>| side.as_ref().map(|side| side.size);
    let (old_size, new_size) = (size(&old), size(&new));
    let is_same = matches!((&old, &new), (Some(old), Some(new)) if old.is_same(new));
    let text = |side: Option<Side>| side.map(|side| decode(side.content)).transpose();
    let same = (Some(String::new()), Some(String::new()));
    let ((old, new), not_text) = match is_same {
        // Such as a binary file with another permission.
        true => (same, None),
        false => match text(old).and_then(|old| Ok((old, text(new)?))) {
            Ok(texts) => (texts, None),
            Err(why) => {
                let not_text = NotText {
                    why,
                    old_size,
                    new_size,
                };
                (same, Some(not_text))
            }
        },
    };
    let max_changes = if large { u32::MAX } else { MAX_CHANGED_LINES };
    let (old, new) = (old.as_deref(), new.as_deref());
    let patch = patch(&file.to_string(), old, new, max_changes, ignore_spaces)?;
    let has_lines = patch.lines().nth(2).is_some();
    Ok(FileDiff {
        is_part: !is_whole(old, new),
        only_spaces: !has_lines && old.unwrap_or("") != new.unwrap_or(""),
        patch,
        old_mode,
        new_mode,
        not_text,
        from: from.cloned(),
        commit,
    })
}

/// The text of a file as a commit has it, as `git show commit:file` writes it.
pub(crate) fn text_at(
    root: &Path,
    commit: CommitId,
    file: &RelPath,
    large: bool,
) -> Result<String, Error> {
    let tree = |stored: &Stored| Ok((None, stored.objects.tree_of(&commit.0)?));
    let (_, side) = in_trees(root, tree, file, limit(large))?;
    let side = side.ok_or(Error::NotFound)?;
    match side.is_file() {
        true => decode(side.content),
        false => Err(Error::NotAFile),
    }
}

fn stored(root: &Path) -> Result<Stored, Error> {
    Stored::of(root)?.ok_or(Error::NotFound)
}

/// The lines of the file on the disk, from zero, that are not in the index. An empty range is the place
/// where lines went away. They are the same changes as the ones of [`diff`].
pub(crate) fn changed_lines(
    root: &Path,
    file: &RelPath,
    large: bool,
) -> Result<Vec<Range<usize>>, Error> {
    let (old, new) = versions(root, Group::Unstaged, file, limit(large))?;
    // The text on the screen is not the one of the link.
    let Some(new) = new.filter(Side::is_file) else {
        return Ok(vec![]);
    };
    let old = decode(old.map_or(vec![], |old| old.content))?;
    let new = decode(new.content)?;
    let diff = compare(&InternedInput::new(lines(&old), lines(&new)));
    let changes = diff.hunks().map(|change| change.after);
    Ok(changes.map(|c| c.start as usize..c.end as usize).collect())
}

/// The version of a file in each of two recorded folders. The old one may not exist.
fn in_trees(
    root: &Path,
    trees: impl Fn(&Stored) -> Result<(Option<ObjectId>, ObjectId), Error>,
    file: &RelPath,
    limit: u64,
) -> Result<(Option<Side>, Option<Side>), Error> {
    let stored = stored(root)?;
    let mut path = stored.prefix.clone();
    path.extend_from_slice(&bytes_of(file.as_path())?);
    let (old, new) = trees(&stored)?;
    let side = |tree| in_tree(&stored.objects, tree, path.as_bstr(), limit);
    Ok((old.map_or(Ok(None), side)?, side(new)?))
}

/// The old and the new version of a file in one group. `None` for one that does not exist.
fn versions(
    root: &Path,
    group: Group,
    file: &RelPath,
    limit: u64,
) -> Result<(Option<Side>, Option<Side>), Error> {
    let loaded = Loaded::of(root)?.ok_or(Error::NotFound)?;
    let mut path = loaded.prefix.clone();
    path.extend_from_slice(&bytes_of(file.as_path())?);
    let path = path.as_bstr();
    let (objects, index) = (&loaded.objects, &loaded.index);
    // Of a file with this flag, Git knows only the name.
    let entry = (index.entry_by_path(path)).filter(|e| !e.flags.contains(Flags::INTENT_TO_ADD));
    let entry = entry.map(|e| (e.mode, e.id));
    let in_index = entry.map(|(mode, id)| recorded(objects, mode, &id, limit));
    Ok(match group {
        Group::Staged => (committed(&loaded, path, limit)?, in_index.transpose()?),
        _ => (in_index.transpose()?, on_disk(&loaded, path, entry, limit)?),
    })
}

/// A version that Git keeps.
fn recorded(objects: &Objects, mode: Mode, id: &ObjectId, limit: u64) -> Result<Side, Error> {
    let mut content = vec![];
    if mode == Mode::COMMIT {
        content = submodule(id);
    } else {
        let size = objects.read(id, Kind::Blob, &mut content)?.len();
        if let Err(refused) = check_size(size as u64, limit)
            && !starts_binary(&*content)?
        {
            return Err(refused);
        }
    }
    Ok(Side::whole(mode, content))
}

/// Git shows a submodule as a file with this line.
fn submodule(commit: &ObjectId) -> Vec<u8> {
    format!("Subproject commit {commit}\n").into()
}

/// The version of the last commit.
fn committed(loaded: &Loaded, path: &BStr, limit: u64) -> Result<Option<Side>, Error> {
    let (repo, objects) = (&loaded.rules.opened.repo, &loaded.objects);
    let Some(commit) = head_commit(repo)? else {
        return Ok(None);
    };
    in_tree(objects, objects.tree_of(&commit)?, path, limit)
}

/// The version of a recorded folder.
fn in_tree(
    objects: &Objects,
    tree: ObjectId,
    path: &BStr,
    limit: u64,
) -> Result<Option<Side>, Error> {
    let mut files = vec![];
    objects.files(tree, b"".into(), path, &mut files)?;
    let file = files.iter().find(|f| f.path == path);
    file.map(|f| recorded(objects, mode_of(f.kind), &f.id, limit))
        .transpose()
}

/// A file that Git knows only by name, as it would keep it.
pub(crate) fn added(loaded: &Loaded, path: &BStr, limit: u64) -> Result<File, Error> {
    let side = on_disk(loaded, path, None, limit)?.ok_or(Error::NotFound)?;
    let kind = hash_kind(&loaded.rules.opened.config);
    let id = gix::objs::compute_hash(kind, Kind::Blob, &side.content);
    // It is not all here.
    check_size(side.size, side.content.len() as u64)?;
    Ok(File {
        path: path.to_owned(),
        mode: side.mode,
        id: id.map_err(|e| Error::Other(e.to_string()))?,
        content: Some(side.content),
    })
}

/// The version on the disk, as Git would keep it. `entry` is the one of the index.
pub(crate) fn on_disk(
    loaded: &Loaded,
    path: &BStr,
    entry: Option<(Mode, ObjectId)>,
    limit: u64,
) -> Result<Option<Side>, Error> {
    let Opened { repo, .. } = &*loaded.rules.opened;
    let at = rel(path)?;
    let parent = at.as_path().parent().unwrap_or(Path::new(""));
    if !has_folder(&repo.workdir, parent, &mut HashMap::new()) {
        return Ok(None);
    }
    let file = at.under(&repo.workdir);
    let meta = match Metadata::from_path_no_follow(&file) {
        Err(e) if is_missing(&e) => return Ok(None),
        meta => meta?,
    };
    let was = entry.map(|(mode, _)| mode);
    if meta.is_dir() {
        return match entry {
            Some((Mode::COMMIT, id)) => {
                let now = repo_at(&file)?.map(|repo| head_commit(&repo)).transpose()?;
                // Without its files, it is still the recorded one.
                let content = submodule(&now.flatten().unwrap_or(id));
                Ok(Some(Side::whole(Mode::COMMIT, content)))
            }
            Some(_) => Ok(None),
            None => Err(Error::NotAFile),
        };
    }
    if meta.is_symlink() {
        let content = bytes_of(&fs::read_link(&file)?)?.into();
        return Ok(Some(Side::whole(Mode::SYMLINK, content)));
    }
    if !meta.is_file() {
        return Err(Error::NotAFile);
    }
    let setup = Setup::of(loaded, path)?;
    let is_text_of_link = was == Some(Mode::SYMLINK) && !setup.symlinks;
    let mode = match was {
        _ if is_text_of_link => Mode::SYMLINK,
        _ if setup.file_mode && meta.is_executable() => Mode::FILE_EXECUTABLE,
        Some(Mode::FILE_EXECUTABLE) if !setup.file_mode => Mode::FILE_EXECUTABLE,
        _ => Mode::FILE,
    };
    let content = match is_text_of_link {
        true => {
            check_size(meta.len(), limit)?;
            fs::read(&file)?
        }
        false => {
            let id = entry
                .map(|(_, id)| id)
                .filter(|_| was != Some(Mode::COMMIT));
            match Compare::new(repo, &setup)?.content(id.as_ref(), path, limit) {
                // Nobody should agree to open a large file only to read that it is binary.
                Err(Error::Large(size) | Error::TooLarge(size))
                    if starts_binary(fs::File::open(&file)?)? =>
                {
                    return Ok(Some(Side {
                        mode,
                        size,
                        content: vec![0],
                    }));
                }
                content => content?,
            }
        }
    };
    Ok(Some(Side::whole(mode, content)))
}

/// The changes from a content to another: the lines of the old one, and then the ones of the new.
pub(crate) fn hunks(old: &[u8], new: &[u8]) -> Vec<(Range<usize>, Range<usize>)> {
    let (old, new) = without_common_end(old, new);
    let diff = compare(&InternedInput::new(byte_lines(old), byte_lines(new)));
    let range = |lines: Range<u32>| lines.start as usize..lines.end as usize;
    let hunks = diff.hunks().map(|h| (range(h.before), range(h.after)));
    hunks.collect()
}

/// Git leaves out the end that both have, in blocks, when nobody asks for the lines around the changes. With
/// the same lines many times, that decides which of them is the new one.
fn without_common_end<'a>(old: &'a [u8], new: &'a [u8]) -> (&'a [u8], &'a [u8]) {
    const BLOCK: usize = 1024;
    let blocks = old.rchunks_exact(BLOCK).zip(new.rchunks_exact(BLOCK));
    let same = blocks.take_while(|(old, new)| old == new).count() * BLOCK;
    // Up to the end of the line that the cut would leave without its end.
    let end = &old[old.len() - same..];
    let same = end.find_byte(b'\n').map_or(0, |at| same - at - 1);
    (&old[..old.len() - same], &new[..new.len() - same])
}

fn compare<T: AsRef<[u8]>>(input: &InternedInput<T>) -> Diff {
    let mut diff = Diff::compute(Algorithm::Myers, input);
    diff.postprocess_lines(input);
    diff
}

/// A line that is the same as another one when only their spaces differ, with the rule of `git diff -w`.
#[derive(Default)]
struct Loose<'a>(&'a str);

impl Loose<'_> {
    fn bytes(&self) -> impl Iterator<Item = u8> {
        let is_space = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n');
        self.0.bytes().filter(move |b| !is_space(b))
    }
}

impl PartialEq for Loose<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes().eq(other.bytes())
    }
}

impl Eq for Loose<'_> {}

impl Hash for Loose<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.bytes().for_each(|b| state.write_u8(b));
    }
}

/// Like `compare`, but ignores spaces.
fn compare_loose(old: &[&str], new: &[&str]) -> Diff {
    let mut input = InternedInput::default();
    input.update_before(old.iter().map(|line| Loose(line)));
    input.update_after(new.iter().map(|line| Loose(line)));
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    // Where a change may be in more than one place, Git decides by how far each line is from the margin. Here
    // equal lines may not have the same distance, so each one goes by its number.
    let numbers: Vec<_> = (0..old.len().max(new.len()) as u32).map(Token).collect();
    let before = input.before.as_ptr();
    diff.postprocess_with_heuristic(&input, |tokens: &[Token], change, first_end| {
        let lines = if tokens.as_ptr() == before { old } else { new };
        let indent = |at: Token| IndentLevel::for_ascii_line(lines[at.0 as usize].bytes(), 8);
        let numbers = &numbers[..tokens.len()];
        IndentHeuristic::new(indent).best_slider_end(numbers, change, first_end)
    });
    diff
}

fn is_whole(old: Option<&str>, new: Option<&str>) -> bool {
    old.map_or(0, str::len) + new.map_or(0, str::len) <= MAX_WHOLE_BYTES
}

/// `None` for a version that does not exist.
fn patch(
    name: &str,
    old: Option<&str>,
    new: Option<&str>,
    max_changes: u32,
    ignore_spaces: bool,
) -> Result<String, Error> {
    let name = name.replace(char::is_control, "?");
    let header = |sign: &str, side: Option<&str>, folder: &str| match side {
        Some(_) => format!("{sign} {folder}/{name}\n"),
        None => format!("{sign} /dev/null\n"),
    };
    let mut patch = header("---", old, "a") + &header("+++", new, "b");
    let whole = is_whole(old, new);
    let (old_text, new_text) = (old.unwrap_or(""), new.unwrap_or(""));
    let context = match whole {
        true => u32::MAX,
        false => CONTEXT,
    };
    let (old, new): (Vec<_>, Vec<_>) = (lines(old_text).collect(), lines(new_text).collect());
    let diff = match ignore_spaces {
        true => compare_loose(&old, &new),
        false => compare(&InternedInput::new(lines(old_text), lines(new_text))),
    };
    let (added, removed) = (diff.count_additions(), diff.count_removals());
    if added.saturating_add(removed) > max_changes {
        return Err(Error::ManyChanges { added, removed });
    }
    let changes: Vec<_> = diff.hunks().collect();

    let near = context.saturating_mul(2);
    for group in changes.chunk_by(|a, b| b.before.start - a.before.end <= near) {
        let (first, last) = (&group[0], &group[group.len() - 1]);
        let before = first.before.start.min(context);
        let after = (old.len() as u32 - last.before.end).min(context);
        let range = |start: u32, end: u32| {
            let (start, count) = (start - before, end + after - (start - before));
            // Without lines, it is the one before.
            format!("{},{count}", start + u32::from(count > 0))
        };
        patch += &format!(
            "@@ -{} +{} @@\n",
            range(first.before.start, last.before.end),
            range(first.after.start, last.after.end),
        );
        let mut add = |sign: char, lines: &[&str]| {
            for line in lines {
                patch.push(sign);
                patch.push_str(line);
                if !line.ends_with('\n') {
                    patch.push_str("\n\\ No newline at end of file\n");
                }
            }
        };
        // The lines that did not change come from the new version, as in Git, which counts when only their
        // spaces changed.
        let mut at = first.after.start - before;
        for change in group {
            add(' ', &new[at as usize..change.after.start as usize]);
            add(
                '-',
                &old[change.before.start as usize..change.before.end as usize],
            );
            add(
                '+',
                &new[change.after.start as usize..change.after.end as usize],
            );
            at = change.after.end;
        }
        add(' ', &new[at as usize..(at + after) as usize]);
    }
    Ok(patch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_patch() {
        let head = "--- a/x\n+++ b/x\n";
        let is = |old, new, hunks: &str| {
            assert_eq!(
                patch("x", old, new, 9, false).unwrap(),
                format!("{head}{hunks}")
            );
        };
        is(Some("a\n"), Some("a\n"), "");
        is(
            Some("a\nb\nc\n"),
            Some("a\nB\nc\n"),
            "@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n",
        );
        is(
            Some("a\nb"),
            Some("a\nb\n"),
            "@@ -1,2 +1,2 @@\n a\n-b\n\\ No newline at end of file\n+b\n",
        );
        is(Some("a\r\n"), Some("a\n"), "@@ -1,1 +1,1 @@\n-a\r\n+a\n");
        is(Some(""), Some("a\n"), "@@ -0,0 +1,1 @@\n+a\n");
        let empty = patch("x", None, Some(""), 9, false).unwrap();
        assert_eq!(empty, "--- /dev/null\n+++ b/x\n");
        assert_eq!(
            patch("a\nb", Some("a\n"), None, 9, false).unwrap(),
            "--- a/a?b\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-a\n"
        );
    }

    #[test]
    fn a_patch_may_ignore_spaces() {
        let is = |old, new, hunks: &str| {
            let patch = patch("x", Some(old), Some(new), 9, true).unwrap();
            assert_eq!(patch, format!("--- a/x\n+++ b/x\n{hunks}"));
        };
        is("f(a, b)\r\n\tc", " f(a,b) \nc\n", "");
        // The line that did not change has the text of the new version.
        is("a b\nc\n", "a  b\nd\n", "@@ -1,2 +1,2 @@\n a  b\n-c\n+d\n");
        is("a\n", "a\n \n", "@@ -1,1 +1,2 @@\n a\n+ \n");
        is(
            "a\nb\n",
            " a",
            "@@ -1,2 +1,1 @@\n  a\n\\ No newline at end of file\n-b\n",
        );
        // Letters do not go from a line to another.
        is("a\nb\n", "ab\n", "@@ -1,2 +1,1 @@\n-a\n-b\n+ab\n");
    }

    #[test]
    fn a_large_file_has_only_the_lines_near_a_change() {
        let line = "x".repeat(99) + "\n";
        let same = line.repeat(20_000);
        let text = |a: &str, b: &str| format!("{a}\n{same}{b}\n{same}");
        let (old, new) = (text("a", "b"), text("A", "B"));
        let patch = patch("x", Some(&old), Some(&new), 4, false).unwrap();
        let hunks: Vec<_> = patch.lines().filter(|l| l.starts_with("@@")).collect();
        assert_eq!(hunks, ["@@ -1,11 +1,11 @@", "@@ -19992,21 +19992,21 @@"]);
        assert_eq!(patch.lines().count(), 2 + 2 + 12 + 22);
    }

    #[test]
    fn many_changes_need_an_agreement() {
        let (added, removed) = (2, 1);
        let is = |max| patch("x", Some("a\n"), Some("b\nc\n"), max, false);
        assert!(is(3).is_ok());
        assert_eq!(is(2), Err(Error::ManyChanges { added, removed }));
    }
}
