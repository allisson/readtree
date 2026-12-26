//! The lines that changed in one file (docs/spec.md, section 4.4, G5).

use crate::git::{Opened, bytes_of, head_commit, repo_at};
use crate::path::RelPath;
use crate::read::{check_size, decode};
use crate::status::{Compare, Group, Loaded, Setup, has_folder, is_missing, mode_of, rel};
use crate::{Error, objects::Objects};
use gix::ObjectId;
use gix::bstr::{BStr, ByteSlice};
use gix::index::entry::{Flags, Mode};
use gix::index::fs::Metadata;
use gix::objs::Kind;
use gix_imara_diff::{Algorithm, Diff, InternedInput, sources::lines};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Up to this size, the patch has the whole file, so that the person can show the unchanged lines.
const MAX_WHOLE_BYTES: usize = 5 * 1024 * 1024;

/// How many unchanged lines come around each change in a larger file.
const CONTEXT: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    /// In the unified format. It has no `@@` when no line changed.
    pub patch: String,
    /// The type and the permission, as Git writes them. `None` when the file did not exist.
    pub old_mode: Option<u32>,
    /// `None` when the file does not exist anymore.
    pub new_mode: Option<u32>,
}

/// One version of the file.
struct Side {
    mode: Mode,
    content: Vec<u8>,
}

pub(crate) fn diff(
    root: &Path,
    group: Group,
    file: &RelPath,
    limit: u64,
) -> Result<FileDiff, Error> {
    let loaded = Loaded::of(root)?.ok_or(Error::NotFound)?;
    let mut path = loaded.prefix.clone();
    path.extend_from_slice(&bytes_of(file.as_path())?);
    let path = path.as_bstr();
    let (objects, index) = (&loaded.objects, &loaded.index);
    // Of a file with this flag, Git knows only the name.
    let entry = (index.entry_by_path(path)).filter(|e| !e.flags.contains(Flags::INTENT_TO_ADD));
    let entry = entry.map(|e| (e.mode, e.id));
    let in_index = entry.map(|(mode, id)| recorded(objects, mode, &id, limit));
    let (old, new) = match group {
        Group::Staged => (committed(&loaded, path, limit)?, in_index.transpose()?),
        _ => (in_index.transpose()?, on_disk(&loaded, path, entry, limit)?),
    };
    if old.is_none() && new.is_none() {
        return Err(Error::NotFound);
    }
    let mode = |side: &Option<Side>| side.as_ref().map(|side| side.mode.bits());
    let (old_mode, new_mode) = (mode(&old), mode(&new));
    let content = |side: Option<Side>| side.map(|side| side.content);
    let (old, new) = (content(old), content(new));
    let patch = match old == new {
        // Such as a binary file with another permission.
        true => patch(&file.to_string(), Some(""), Some("")),
        false => {
            let (old, new) = (old.map(decode).transpose()?, new.map(decode).transpose()?);
            patch(&file.to_string(), old.as_deref(), new.as_deref())
        }
    };
    Ok(FileDiff {
        patch,
        old_mode,
        new_mode,
    })
}

/// A version that Git keeps.
fn recorded(objects: &Objects, mode: Mode, id: &ObjectId, limit: u64) -> Result<Side, Error> {
    let mut content = vec![];
    if mode == Mode::COMMIT {
        content = submodule(id);
    } else {
        let size = objects.read(id, Kind::Blob, &mut content)?.len();
        check_size(size as u64, limit)?;
    }
    Ok(Side { mode, content })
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
    let mut files = vec![];
    objects.files(objects.tree_of(&commit)?, b"".into(), path, &mut files)?;
    let file = files.iter().find(|f| f.path == path);
    file.map(|f| recorded(objects, mode_of(f.kind), &f.id, limit))
        .transpose()
}

/// The version on the disk, as Git would keep it. `entry` is the one of the index.
fn on_disk(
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
                Ok(Some(Side {
                    mode: Mode::COMMIT,
                    // Without its files, it is still the recorded one.
                    content: submodule(&now.flatten().unwrap_or(id)),
                }))
            }
            Some(_) => Ok(None),
            None => Err(Error::NotAFile),
        };
    }
    if meta.is_symlink() {
        return Ok(Some(Side {
            mode: Mode::SYMLINK,
            content: bytes_of(&fs::read_link(&file)?)?.into(),
        }));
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
            Compare::new(repo, &setup)?.content(id.as_ref(), path, limit)?
        }
    };
    Ok(Some(Side { mode, content }))
}

/// `None` for a version that does not exist.
fn patch(name: &str, old: Option<&str>, new: Option<&str>) -> String {
    let name = name.replace(char::is_control, "?");
    let header = |sign: &str, side: Option<&str>, folder: &str| match side {
        Some(_) => format!("{sign} {folder}/{name}\n"),
        None => format!("{sign} /dev/null\n"),
    };
    let mut patch = header("---", old, "a") + &header("+++", new, "b");
    let (old, new) = (old.unwrap_or(""), new.unwrap_or(""));
    let context = match old.len() + new.len() <= MAX_WHOLE_BYTES {
        true => u32::MAX,
        false => CONTEXT,
    };
    let input = InternedInput::new(lines(old), lines(new));
    let mut diff = Diff::compute(Algorithm::Myers, &input);
    diff.postprocess_lines(&input);
    let changes: Vec<_> = diff.hunks().collect();
    let lines = |side: &[_]| -> Vec<&str> { side.iter().map(|&t| input.interner[t]).collect() };
    let (old, new) = (lines(&input.before), lines(&input.after));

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
        let mut at = first.before.start - before;
        for change in group {
            add(' ', &old[at as usize..change.before.start as usize]);
            add(
                '-',
                &old[change.before.start as usize..change.before.end as usize],
            );
            add(
                '+',
                &new[change.after.start as usize..change.after.end as usize],
            );
            at = change.before.end;
        }
        add(' ', &old[at as usize..(at + after) as usize]);
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_patch() {
        let head = "--- a/x\n+++ b/x\n";
        let is = |old, new, hunks: &str| {
            assert_eq!(patch("x", old, new), format!("{head}{hunks}"));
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
        assert_eq!(patch("x", None, Some("")), "--- /dev/null\n+++ b/x\n");
        assert_eq!(
            patch("a\nb", Some("a\n"), None),
            "--- a/a?b\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-a\n"
        );
    }

    #[test]
    fn a_large_file_has_only_the_lines_near_a_change() {
        let line = "x".repeat(99) + "\n";
        let same = line.repeat(20_000);
        let text = |a: &str, b: &str| format!("{a}\n{same}{b}\n{same}");
        let patch = patch("x", Some(&text("a", "b")), Some(&text("A", "B")));
        let hunks: Vec<_> = patch.lines().filter(|l| l.starts_with("@@")).collect();
        assert_eq!(hunks, ["@@ -1,4 +1,4 @@", "@@ -19999,7 +19999,7 @@"]);
        assert_eq!(patch.lines().count(), 2 + 2 + 5 + 8);
    }
}
