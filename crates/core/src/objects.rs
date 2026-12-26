//! Reads the commits, the folders and the files that Git keeps (docs/spec.md, section 5).

use crate::git::{Repo, join_to, read};
use crate::path::local;
use crate::{Error, MAX_FILE_BYTES};
use gix::ObjectId;
use gix::bstr::{BStr, BString};
use gix::objs::tree::EntryKind;
use gix::objs::{CommitRefIter, Find as _, FindHeader as _, Kind, TreeRefIter};
use std::fs;
use std::path::PathBuf;

/// With more files than this, the repository was probably made to fill the memory.
const MAX_FILES: usize = 2_000_000;

/// The same limit as in Git.
const MAX_PATH_BYTES: usize = 4096;

pub(crate) struct Objects {
    /// The one of the repository, and the ones it borrows from.
    dirs: Vec<PathBuf>,
    store: gix::odb::Handle,
    kind: gix::hash::Kind,
}

/// One file of a commit.
pub(crate) struct Recorded {
    pub path: BString,
    pub kind: EntryKind,
    pub id: ObjectId,
}

impl Objects {
    /// Checks every file that `gix` opens by itself: a link here could lead to another computer.
    ///
    /// shortcut: `refs/replace` is not used. Pass the replacements to the store if someone needs them.
    pub fn open(repo: &Repo, kind: gix::hash::Kind) -> Result<Self, Error> {
        let mut dirs = vec![];
        let mut todo = vec![local(&repo.common_dir.join("objects"))?];
        while let Some(dir) = todo.pop() {
            if dirs.contains(&dir) {
                continue;
            }
            let folders = [dir.clone(), dir.join("info"), dir.join("pack")];
            for folder in &folders {
                let items = match local(folder) {
                    Err(Error::NotFound) => continue,
                    real => match real? == *folder {
                        true => fs::read_dir(folder)?,
                        false => return Err(Error::Outside),
                    },
                };
                for item in items {
                    let kind = item?.file_type()?;
                    // Git keeps more folders here, such as `info/commit-graphs`, and `gix` does not look into them.
                    if !kind.is_file() && !kind.is_dir() {
                        return Err(Error::Outside);
                    }
                }
            }
            if let Some(borrowed) = read(&dir.join("info/alternates"))? {
                let borrowed = gix::odb::alternate::parse(&borrowed)
                    .map_err(|e| Error::Other(e.to_string()))?;
                for other in borrowed {
                    todo.push(join_to(&dir)(
                        &gix::path::into_bstr(other).map_err(|_| Error::UnsupportedEncoding)?,
                    )?);
                }
            }
            dirs.push(dir);
        }
        Ok(Self {
            store: gix::odb::at(&dirs[0], kind)?,
            dirs,
            kind,
        })
    }

    /// Reads an object to `buffer`. In a partial clone, it may not be there, and nothing downloads it.
    pub fn read<'a>(
        &self,
        id: &ObjectId,
        kind: Kind,
        buffer: &'a mut Vec<u8>,
    ) -> Result<&'a [u8], Error> {
        let other = |e: gix::Error| Error::Other(e.to_string());
        let hex = id.to_string();
        for dir in &self.dirs {
            let folder = dir.join(&hex[..2]);
            let Ok(meta) = fs::symlink_metadata(&folder) else {
                continue;
            };
            let file = fs::symlink_metadata(folder.join(&hex[2..]));
            if !meta.is_dir() || file.is_ok_and(|m| !m.is_file()) {
                return Err(Error::Outside);
            }
        }
        let header = self.store.try_header(id).map_err(other)?;
        let header = header.ok_or(Error::MissingObject)?;
        if header.size > MAX_FILE_BYTES {
            return Err(Error::TooLarge(header.size));
        }
        let found = self.store.try_find(id, buffer).map_err(other)?;
        let found = found.ok_or(Error::MissingObject)?;
        match found.kind == kind {
            true => Ok(found.data),
            false => Err(Error::Other("a Git object is not valid".into())),
        }
    }

    /// The folder that a commit recorded.
    pub fn tree_of(&self, commit: &ObjectId) -> Result<ObjectId, Error> {
        let mut buffer = vec![];
        let commit = self.read(commit, Kind::Commit, &mut buffer)?;
        CommitRefIter::from_bytes(commit, self.kind)
            .tree_id()
            .map_err(|e| Error::Other(e.to_string()))
    }

    /// Every file of a recorded folder that is inside `prefix`, which is empty or ends with `/`.
    /// `at` is where the folder is.
    pub fn files(
        &self,
        tree: ObjectId,
        at: &BStr,
        prefix: &BStr,
        found: &mut Vec<Recorded>,
    ) -> Result<(), Error> {
        let mut buffer = vec![];
        let mut todo = vec![(at.to_owned(), tree)];
        // Folders count too: a few objects can stand for a huge number of empty ones.
        let mut seen = 0;
        while let Some((folder, tree)) = todo.pop() {
            let tree = self.read(&tree, Kind::Tree, &mut buffer)?;
            for entry in TreeRefIter::from_bytes(tree, self.kind) {
                let entry = entry.map_err(|e| Error::Other(e.to_string()))?;
                let mut path = folder.clone();
                path.extend_from_slice(entry.filename);
                seen += 1;
                if seen > MAX_FILES || path.len() > MAX_PATH_BYTES {
                    return Err(Error::Other("the repository has too many files".into()));
                }
                let (id, kind) = (entry.oid.to_owned(), entry.mode.kind());
                if kind == EntryKind::Tree {
                    path.push(b'/');
                    if path.starts_with(prefix) || prefix.starts_with(&path) {
                        todo.push((path, id));
                    }
                } else if path.starts_with(prefix) {
                    found.push(Recorded { path, kind, id });
                }
            }
        }
        Ok(())
    }
}
