//! Reads the commits, the folders and the files that Git keeps (docs/spec.md, section 5).

use crate::git::{Repo, join_to, read};
use crate::path::local;
use crate::{Error, MAX_FILE_BYTES};
use gix::ObjectId;
use gix::bstr::{BStr, BString, ByteSlice as _};
use gix::objs::tree::EntryKind;
use gix::objs::{CommitRefIter, Find as _, FindHeader as _, Kind, TagRefIter, TreeRefIter};
use std::collections::{BTreeMap, HashSet};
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

/// One file that is not the same in two recorded folders. `None` for the side that does not have it.
pub(crate) struct Changed {
    pub path: BString,
    pub old: Option<(EntryKind, ObjectId)>,
    pub new: Option<(EntryKind, ObjectId)>,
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

    /// The size of an object. In a partial clone, it may not be there, and nothing downloads it.
    pub fn size(&self, id: &ObjectId) -> Result<u64, Error> {
        Ok(self.header(id)?.size)
    }

    /// Reads an object to `buffer`.
    pub fn read<'a>(
        &self,
        id: &ObjectId,
        kind: Kind,
        buffer: &'a mut Vec<u8>,
    ) -> Result<&'a [u8], Error> {
        let header = self.header(id)?;
        if header.size > MAX_FILE_BYTES {
            return Err(Error::TooLarge(header.size));
        }
        let found = self.store.try_find(id, buffer);
        let found = found.map_err(|e| Error::Other(e.to_string()))?;
        let found = found.ok_or(Error::MissingObject)?;
        match found.kind == kind {
            true => Ok(found.data),
            false => Err(Error::Other("a Git object is not valid".into())),
        }
    }

    fn header(&self, id: &ObjectId) -> Result<gix::objs::Header, Error> {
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
        let header = self.store.try_header(id);
        let header = header.map_err(|e| Error::Other(e.to_string()))?;
        header.ok_or(Error::MissingObject)
    }

    /// The commit of a tag, which may have an object of its own, and lead to another tag.
    pub fn tagged(&self, mut id: ObjectId) -> Result<ObjectId, Error> {
        /// More than anyone makes, so that a list made to waste time ends.
        const MAX_TAGS: usize = 100;
        for _ in 0..MAX_TAGS {
            match self.header(&id)?.kind {
                Kind::Commit => return Ok(id),
                Kind::Tag => {
                    let mut buffer = vec![];
                    let tag = self.read(&id, Kind::Tag, &mut buffer)?;
                    let target = TagRefIter::from_bytes(tag, self.kind).target_id();
                    id = target.map_err(|e| Error::Other(e.to_string()))?;
                }
                Kind::Tree | Kind::Blob => break,
            }
        }
        Err(Error::NotACommit)
    }

    /// The commits whose hash starts with `start`, by hash. More than a few are only in a repository made for that,
    /// or with too few characters to tell them apart.
    pub fn commits_like(&self, start: &str) -> Result<Vec<ObjectId>, Error> {
        const MAX: usize = 20;
        let Ok(start) = gix::hash::Prefix::from_hex(start) else {
            return Ok(vec![]);
        };
        let mut all = HashSet::new();
        let found = self.store.lookup_prefix(start, Some(&mut all));
        found.map_err(|e| Error::Other(e.to_string()))?;
        let mut all = Vec::from_iter(all);
        all.sort();
        let is_commit = |id: &ObjectId| self.header(id).is_ok_and(|h| h.kind == Kind::Commit);
        Ok(all.into_iter().filter(is_commit).take(MAX).collect())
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

    /// What a recorded folder has directly inside it.
    fn entries(&self, tree: &ObjectId) -> Result<BTreeMap<BString, (EntryKind, ObjectId)>, Error> {
        let mut buffer = vec![];
        let tree = self.read(tree, Kind::Tree, &mut buffer)?;
        let entries = TreeRefIter::from_bytes(tree, self.kind).map(|entry| {
            let entry = entry.map_err(|e| Error::Other(e.to_string()))?;
            let what = (entry.mode.kind(), entry.oid.to_owned());
            Ok((entry.filename.to_owned(), what))
        });
        entries.collect()
    }

    /// What a recorded folder has at `path`, which may end with `/`.
    pub fn at(&self, tree: ObjectId, path: &BStr) -> Result<Option<(EntryKind, ObjectId)>, Error> {
        let mut found = Some((EntryKind::Tree, tree));
        for name in path.split_str("/").filter(|name| !name.is_empty()) {
            let Some((EntryKind::Tree, tree)) = found else {
                return Ok(None);
            };
            let mut buffer = vec![];
            let tree = self.read(&tree, Kind::Tree, &mut buffer)?;
            found = None;
            for entry in TreeRefIter::from_bytes(tree, self.kind) {
                let entry = entry.map_err(|e| Error::Other(e.to_string()))?;
                if entry.filename == name {
                    found = Some((entry.mode.kind(), entry.oid.to_owned()));
                    break;
                }
            }
        }
        Ok(found)
    }

    /// Whether two recorded folders have the same at `path`. It stops at the first folder that is the same.
    pub fn is_same(&self, mut a: ObjectId, mut b: ObjectId, path: &BStr) -> Result<bool, Error> {
        for name in path.split_str("/") {
            if a == b {
                return Ok(true);
            }
            match (self.at(a, name.into())?, self.at(b, name.into())?) {
                (Some((EntryKind::Tree, x)), Some((EntryKind::Tree, y))) => (a, b) = (x, y),
                (x, y) => return Ok(x == y),
            }
        }
        Ok(a == b)
    }

    /// The files inside `prefix`, as in [`Self::files`], that are not the same in two recorded folders. It
    /// does not read the folders that are the same in both.
    pub fn changed(
        &self,
        old: Option<ObjectId>,
        new: ObjectId,
        prefix: &BStr,
    ) -> Result<Vec<Changed>, Error> {
        let mut found = vec![];
        let mut todo = vec![(BString::default(), old, Some(new))];
        let mut seen = 0;
        while let Some((folder, old, new)) = todo.pop() {
            let entries = |tree: Option<ObjectId>| match tree {
                Some(tree) => self.entries(&tree),
                None => Ok(BTreeMap::new()),
            };
            let (mut old, new) = (entries(old)?, entries(new)?);
            let mut pairs: Vec<_> = (new.into_iter())
                .map(|(name, new)| (old.remove(&name), Some(new), name))
                .collect();
            pairs.extend(old.into_iter().map(|(name, old)| (Some(old), None, name)));
            for (old, new, name) in pairs {
                let mut path = folder.clone();
                path.extend_from_slice(&name);
                seen += 1;
                if seen > MAX_FILES || path.len() > MAX_PATH_BYTES {
                    return Err(Error::Other("the commit has too many files".into()));
                }
                if old == new {
                    continue;
                }
                // A folder may take the place of a file, or the other way. Then both changed.
                let split = |side: Option<(EntryKind, ObjectId)>| match side {
                    Some((EntryKind::Tree, id)) => (Some(id), None),
                    side => (None, side),
                };
                let ((old_tree, old), (new_tree, new)) = (split(old), split(new));
                if path.starts_with(prefix) && (old.is_some() || new.is_some()) {
                    let path = path.clone();
                    found.push(Changed { path, old, new });
                }
                path.push(b'/');
                let is_near = path.starts_with(prefix) || prefix.starts_with(&path);
                if is_near && (old_tree.is_some() || new_tree.is_some()) {
                    todo.push((path, old_tree, new_tree));
                }
            }
        }
        Ok(found)
    }
}
