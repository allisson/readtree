//! What changed since the last commit (docs/spec.md, section 4.4, G3 and G4).
//!
//! The answer is the one of `git status`, without running Git nor any program that the repository asks for,
//! and without refreshing the index.

use crate::git::{
    Opened, Repo, Rules, bytes_of, file_of_person, global_config, hash_kind, head_commit, index,
    read, repo_at, system_config,
};
use crate::objects::Objects;
use crate::path::RelPath;
use crate::read::check_size;
use crate::renames::{self, File};
use crate::{Error, MAX_FILE_BYTES, diff};
use gix::ObjectId;
use gix::attrs::search::{MetadataCollection, Outcome};
use gix::attrs::{Search, StateRef};
use gix::bstr::{BStr, BString, ByteSlice};
use gix::config::File as Config;
use gix::filter::plumbing::pipeline::{CrlfRoundTripCheck, Options, convert::ToGitOutcome};
use gix::filter::plumbing::{Pipeline, eol};
use gix::glob::pattern::Case;
use gix::index::entry::{Flags, Mode, Stage, Stat};
use gix::index::fs::Metadata;
use gix::index::{Entry, State};
use gix::objs::Kind;
use gix::objs::tree::EntryKind;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

/// In the order of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Conflict,
    Unstaged,
    Staged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    /// With another name or in another folder. Its content may have changed too.
    Renamed,
    /// Such as a file replaced by a symbolic link.
    Type,
    Untracked,
    Conflict,
    /// Its date is another, and knowing if its content changed needs a program that the app does not run.
    NotCompared,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub group: Group,
    pub kind: ChangeKind,
    pub path: RelPath,
    /// The old name of one that is [`ChangeKind::Renamed`].
    pub from: Option<RelPath>,
    /// A whole repository inside the project, which Git does not look into.
    pub is_folder: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// By group, and then by path.
    pub changes: Vec<Change>,
    /// The project is a folder of a larger repository, and the changes are only the ones inside it.
    pub is_part: bool,
}

/// The changes of the repository of `root`. `None` without Git.
pub(crate) fn status(root: &Path) -> Result<Option<Status>, Error> {
    let Some(loaded) = Loaded::of(root)? else {
        return Ok(None);
    };
    let Loaded {
        rules,
        objects,
        index,
        prefix,
    } = &loaded;
    let Opened { repo, case, .. } = &*rules.opened;
    let mut found = Found {
        prefix: prefix.as_bstr(),
        changes: vec![],
    };
    staged(repo, objects, index, &mut found)?;
    unstaged(&loaded, &mut found)?;
    untracked(root, rules, *case, index, &mut found)?;
    let mut changes = found.changes;
    changes.sort_by(|(a, path_a), (b, path_b)| (a.group, path_a).cmp(&(b.group, path_b)));
    Ok(Some(Status {
        changes: changes.into_iter().map(|(change, _)| change).collect(),
        is_part: !prefix.is_empty(),
    }))
}

/// What Git has of a project.
pub(crate) struct Loaded {
    pub rules: Rc<Rules>,
    pub objects: Objects,
    pub index: State,
    /// Where the project is in the repository. Empty, or ends with `/`.
    pub prefix: BString,
}

impl Loaded {
    /// `None` without Git.
    pub fn of(root: &Path) -> Result<Option<Self>, Error> {
        let Some(rules) = Rules::of(root)? else {
            return Ok(None);
        };
        let Opened { repo, config, .. } = &*rules.opened;
        let objects = Objects::open(repo, hash_kind(config))?;
        let index = match index(repo, config)? {
            Some(file) => expanded(file.into_parts().0, &objects)?,
            None => State::new(hash_kind(config)),
        };
        let prefix = prefix_of(root, repo)?;
        Ok(Some(Self {
            rules,
            objects,
            index,
            prefix,
        }))
    }
}

/// Where a project is in its repository. Empty, or ends with `/`.
pub(crate) fn prefix_of(root: &Path, repo: &Repo) -> Result<BString, Error> {
    let mut prefix = bytes_of(root.strip_prefix(&repo.workdir).unwrap_or(root))?;
    if !prefix.is_empty() {
        prefix.push(b'/');
    }
    Ok(prefix)
}

struct Found<'a> {
    prefix: &'a BStr,
    /// With the path from the root of the repository.
    changes: Vec<(Change, BString)>,
}

impl Found<'_> {
    fn add(&mut self, group: Group, kind: ChangeKind, path: &BStr) -> Result<(), Error> {
        let change = Change {
            group,
            kind,
            path: self.inside(path)?,
            from: None,
            is_folder: false,
        };
        self.changes.push((change, path.to_owned()));
        Ok(())
    }

    /// The files that are only on one side, or that have another name on each one.
    fn add_one_sided(
        &mut self,
        group: Group,
        objects: &Objects,
        mut deleted: Vec<File>,
        mut added: Vec<File>,
    ) -> Result<(), Error> {
        deleted.sort_by(|a, b| a.path.cmp(&b.path));
        added.sort_by(|a, b| a.path.cmp(&b.path));
        for (path, kind, from) in renames::changes(objects, deleted, added) {
            self.add(group, kind, path.as_bstr())?;
            let from = from.map(|from| self.inside(from.as_bstr())).transpose()?;
            self.changes.last_mut().unwrap().0.from = from;
        }
        Ok(())
    }

    fn inside(&self, path: &BStr) -> Result<RelPath, Error> {
        let inside = path.strip_prefix(self.prefix.as_bytes()).unwrap_or(path);
        rel(inside.as_bstr())
    }
}

/// Checks a path that comes from the data of Git, which is as untrusted as the rest of the project.
///
/// shortcut: a name that Windows does not accept, such as `a:b`, makes the whole list fail there. Show it
/// as deleted if someone has such a repository on Windows.
pub(crate) fn rel(path: &BStr) -> Result<RelPath, Error> {
    let options = gix::validate::path::component::Options {
        protect_windows: cfg!(windows),
        ..Default::default()
    };
    let mut found = RelPath::root();
    for name in path.split_str("/") {
        let name = gix::validate::path::component(name.as_bstr(), None, options)
            .map_err(|_| Error::Outside)?;
        let name = gix::path::from_bstr(name).map_err(|_| Error::UnsupportedEncoding)?;
        found = found.child(name.as_os_str());
    }
    Ok(found)
}

/// With a sparse checkout, one entry may stand for a folder that is not on the disk.
fn expanded(mut index: State, objects: &Objects) -> Result<State, Error> {
    let mut files = vec![];
    for entry in index.entries().iter().filter(|e| e.mode == Mode::DIR) {
        objects.files(entry.id, entry.path(&index), b"".into(), &mut files)?;
    }
    if files.is_empty() {
        return Ok(index);
    }
    index.remove_entries(|_, _, entry| entry.mode == Mode::DIR);
    for file in files {
        let mode = mode_of(file.kind);
        let path = file.path.as_bstr();
        index.dangerously_push_entry(Stat::default(), file.id, Flags::SKIP_WORKTREE, mode, path);
    }
    index.sort_entries();
    Ok(index)
}

pub(crate) fn mode_of(kind: EntryKind) -> Mode {
    match kind {
        EntryKind::BlobExecutable => Mode::FILE_EXECUTABLE,
        EntryKind::Link => Mode::SYMLINK,
        EntryKind::Commit => Mode::COMMIT,
        _ => Mode::FILE,
    }
}

fn staged(repo: &Repo, objects: &Objects, index: &State, found: &mut Found) -> Result<(), Error> {
    let mut files = vec![];
    if let Some(commit) = head_commit(repo)? {
        let tree = objects.tree_of(&commit)?;
        objects.files(tree, b"".into(), found.prefix, &mut files)?;
    }
    let mut recorded: HashMap<_, _> = (files.iter())
        .map(|f| (f.path.as_bstr(), (f.kind, f.id)))
        .collect();
    let mut added = vec![];
    let mut last = b"".as_bstr();
    for entry in index.prefixed_entries(found.prefix).unwrap_or_default() {
        let path = entry.path(index);
        if entry.stage() != Stage::Unconflicted {
            recorded.remove(path);
            if path != last {
                found.add(Group::Conflict, ChangeKind::Conflict, path)?;
            }
            last = path;
            continue;
        }
        // Git knows only the name of this one.
        if entry.flags.contains(Flags::INTENT_TO_ADD) {
            continue;
        }
        let is_link = entry.mode == Mode::SYMLINK;
        let is_repo = entry.mode == Mode::COMMIT;
        let is_executable = entry.mode == Mode::FILE_EXECUTABLE;
        let kind = match recorded.remove(path) {
            None => {
                added.push(File {
                    path: path.to_owned(),
                    mode: entry.mode,
                    id: entry.id,
                    content: None,
                });
                continue;
            }
            Some((kind, _))
                if (kind == EntryKind::Link) != is_link
                    || (kind == EntryKind::Commit) != is_repo =>
            {
                ChangeKind::Type
            }
            Some((kind, id))
                if id != entry.id || (kind == EntryKind::BlobExecutable) != is_executable =>
            {
                ChangeKind::Modified
            }
            Some(_) => continue,
        };
        found.add(Group::Staged, kind, path)?;
    }
    let deleted = recorded.into_iter().map(|(path, (kind, id))| File {
        path: path.to_owned(),
        mode: mode_of(kind),
        id,
        content: None,
    });
    found.add_one_sided(Group::Staged, objects, deleted.collect(), added)
}

/// What the configuration says about the files on the disk.
pub(crate) struct Setup {
    hash: gix::hash::Kind,
    case: Case,
    pub file_mode: bool,
    /// Without it, Git writes the target of each symbolic link in a file.
    pub symlinks: bool,
    eol: eol::Configuration,
    /// The filters with a program.
    filters: BTreeSet<BString>,
    /// The content of each file of attributes, from the weakest to the strongest. The flag says that it may
    /// define macros.
    attributes: Vec<(Vec<u8>, PathBuf, bool)>,
}

impl Setup {
    /// Without the attributes.
    fn new(repo: &Repo, config: &Config, case: Case) -> Result<Self, Error> {
        let configs = [config, &global_config(repo)?];
        let flag = |key: &str| {
            let mut values = configs.iter().map(|c| c.boolean(key));
            values.find_map(|v| v.ok().flatten())
        };
        let text = |key: &str| configs.iter().find_map(|c| c.string(key));
        let auto_crlf = match text("core.autocrlf") {
            Some(value) if value.eq_ignore_ascii_case(b"input") => eol::AutoCrlf::Input,
            _ if flag("core.autocrlf") == Some(true) => eol::AutoCrlf::Enabled,
            _ => eol::AutoCrlf::Disabled,
        };
        let eol = text("core.eol").and_then(|value| match value.to_ascii_lowercase().as_slice() {
            b"lf" => Some(eol::Mode::Lf),
            b"crlf" => Some(eol::Mode::CrLf),
            _ => None,
        });
        let mut filters = BTreeSet::new();
        for section in configs
            .iter()
            .filter_map(|c| c.sections_by_name("filter"))
            .flatten()
        {
            let program = |key| section.value(key).is_some_and(|v| !v.is_empty());
            if let Some(name) = section.header().subsection_name()
                && (program("clean") || program("process"))
            {
                filters.insert(name.to_owned());
            }
        }
        Ok(Self {
            hash: hash_kind(config),
            case,
            file_mode: cfg!(unix) && flag("core.fileMode").unwrap_or(true),
            symlinks: flag("core.symlinks").unwrap_or(true),
            eol: eol::Configuration { auto_crlf, eol },
            filters,
            attributes: vec![],
        })
    }

    /// With the attributes that say something of one path.
    pub fn of(loaded: &Loaded, path: &BStr) -> Result<Self, Error> {
        let Opened {
            repo, config, case, ..
        } = &*loaded.rules.opened;
        let mut setup = Self::new(repo, config, *case)?;
        let paths = std::iter::once(path);
        setup.attributes = attributes(repo, config, &loaded.objects, &loaded.index, paths)?;
        Ok(setup)
    }
}

fn unstaged(loaded: &Loaded, found: &mut Found) -> Result<(), Error> {
    let Opened {
        repo, config, case, ..
    } = &*loaded.rules.opened;
    let (objects, index) = (&loaded.objects, &loaded.index);
    let mut setup = Setup::new(repo, config, *case)?;
    let entries = index.prefixed_entries(found.prefix).unwrap_or_default();
    let (mut to_read, mut deleted, mut added) = (vec![], vec![], vec![]);
    for looked in in_parts(entries, |part| look(repo, &setup, index, part)) {
        for (entry, look) in looked? {
            match look {
                Look::Changed(ChangeKind::Deleted) => deleted.push(File {
                    path: entry.path(index).to_owned(),
                    mode: entry.mode,
                    id: entry.id,
                    content: None,
                }),
                Look::Changed(ChangeKind::Added) => added.push(entry.path(index)),
                Look::Changed(kind) => found.add(Group::Unstaged, kind, entry.path(index))?,
                Look::Read(reason) => to_read.push((entry, reason)),
            }
        }
    }
    // Git knows only the names of the added ones, so most of the time there are none.
    let mut read = vec![];
    let mut left = MAX_ADDED_BYTES;
    for (at, path) in added.into_iter().enumerate() {
        let file = match deleted.is_empty() || at >= MAX_ADDED {
            true => None,
            false => diff::added(loaded, path, left).ok(),
        };
        match file {
            Some(file) => {
                left -= file.content.as_ref().map_or(0, |c| c.len() as u64);
                read.push(file);
            }
            None => found.add(Group::Unstaged, ChangeKind::Added, path)?,
        }
    }
    found.add_one_sided(Group::Unstaged, objects, deleted, read)?;
    if to_read.is_empty() {
        return Ok(());
    }
    let paths = to_read.iter().map(|(entry, _)| entry.path(index));
    setup.attributes = attributes(repo, config, objects, index, paths)?;
    let compared = in_parts(&to_read, |part| {
        let mut compare = Compare::new(repo, &setup)?;
        let kinds = part.iter().map(|&(entry, reason)| {
            let path = entry.path(index);
            compare.entry(entry, path, reason).map(|kind| (kind, path))
        });
        kinds.collect::<Result<Vec<_>, Error>>()
    });
    for compared in compared {
        for (kind, path) in compared? {
            if let Some(kind) = kind {
                found.add(Group::Unstaged, kind, path)?;
            }
        }
    }
    Ok(())
}

/// How many files that Git knows only by name are read, to find out if they had another one, and how many bytes
/// they may have together. Few people have even one.
const MAX_ADDED: usize = 1_000;
const MAX_ADDED_BYTES: u64 = 100 * 1024 * 1024;

/// Splits the work among a few threads, and gives the results in order.
fn in_parts<'a, T: Sync, R: Send>(items: &'a [T], work: impl Fn(&'a [T]) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let size = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work = &work;
        let running: Vec<_> = (items.chunks(size))
            .map(|part| scope.spawn(move || work(part)))
            .collect();
        (running.into_iter())
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e))
            })
            .collect()
    })
}

#[derive(Clone, Copy)]
struct Reason {
    is_link: bool,
    /// It has the date and the size of the index, but is as new as the index. It may have changed right
    /// after it.
    is_recent: bool,
}

/// What the disk says of a file without reading it.
enum Look {
    Changed(ChangeKind),
    /// Its content must be compared.
    Read(Reason),
}

/// Compares the files on the disk with the dates and sizes in the index. The ones not in the result are the
/// same.
fn look<'a>(
    repo: &Repo,
    setup: &Setup,
    index: &State,
    entries: &'a [Entry],
) -> Result<Vec<(&'a Entry, Look)>, Error> {
    let mut folders = HashMap::new();
    let mut found = vec![];
    for entry in entries {
        // Git does not look at the ones that the person told it to trust.
        if entry.stage() != Stage::Unconflicted || entry.flags.contains(Flags::ASSUME_VALID) {
            continue;
        }
        let path = rel(entry.path(index))?;
        if let Some(look) = look_at(repo, setup, index, entry, &path, &mut folders) {
            found.push((entry, look));
        }
    }
    Ok(found)
}

fn look_at(
    repo: &Repo,
    setup: &Setup,
    index: &State,
    entry: &Entry,
    path: &RelPath,
    folders: &mut HashMap<PathBuf, bool>,
) -> Option<Look> {
    // A sparse checkout leaves it out.
    let is_left_out = entry.flags.contains(Flags::SKIP_WORKTREE);
    let missing = (!is_left_out).then_some(Look::Changed(ChangeKind::Deleted));
    let parent = path.as_path().parent().unwrap_or(Path::new(""));
    if !has_folder(&repo.workdir, parent, folders) {
        return missing;
    }
    let file = path.under(&repo.workdir);
    let meta = match Metadata::from_path_no_follow(&file) {
        Ok(meta) => meta,
        Err(e) if is_missing(&e) => return missing,
        Err(_) => return Some(Look::Changed(ChangeKind::NotCompared)),
    };
    if entry.mode == Mode::COMMIT {
        return match meta.is_dir() {
            true => submodule(&file, &entry.id).map(Look::Changed),
            false => Some(Look::Changed(ChangeKind::Type)),
        };
    }
    if meta.is_dir() {
        return missing;
    }
    if entry.flags.contains(Flags::INTENT_TO_ADD) {
        return Some(Look::Changed(ChangeKind::Added));
    }
    let is_link = meta.is_symlink();
    let was_link = entry.mode == Mode::SYMLINK;
    let is_text_of_link = was_link && meta.is_file() && !setup.symlinks;
    if is_link != was_link && !is_text_of_link || !is_link && !meta.is_file() {
        return Some(Look::Changed(ChangeKind::Type));
    }
    let was_executable = entry.mode == Mode::FILE_EXECUTABLE;
    if setup.file_mode && !was_link && meta.is_executable() != was_executable {
        return Some(Look::Changed(ChangeKind::Modified));
    }
    let same = Stat::from_fs(&meta).is_ok_and(|s| entry.stat.matches(&s, Default::default()));
    let is_recent = entry.stat.is_racy(index.timestamp(), Default::default());
    (!same || is_recent).then_some(Look::Read(Reason {
        is_link,
        is_recent: same,
    }))
}

pub(crate) fn is_missing(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
    )
}

/// Each part of `folder` is a real folder, and not a link. For Git, what is behind a link is not there.
pub(crate) fn has_folder(
    workdir: &Path,
    folder: &Path,
    known: &mut HashMap<PathBuf, bool>,
) -> bool {
    let Some(parent) = folder.parent() else {
        return true;
    };
    if let Some(known) = known.get(folder) {
        return *known;
    }
    let is_folder = has_folder(workdir, parent, known)
        && fs::symlink_metadata(workdir.join(folder)).is_ok_and(|m| m.is_dir());
    known.insert(folder.to_path_buf(), is_folder);
    is_folder
}

/// Only its commit counts, and not the changes inside it.
fn submodule(folder: &Path, recorded: &ObjectId) -> Option<ChangeKind> {
    match repo_at(folder).and_then(|repo| repo.map_or(Ok(None), |repo| head_commit(&repo))) {
        Ok(Some(now)) => (now != *recorded).then_some(ChangeKind::Modified),
        // Its files were not downloaded.
        Ok(None) => None,
        Err(_) => Some(ChangeKind::NotCompared),
    }
}

/// Reads the files of attributes that say something of `paths`.
fn attributes<'a>(
    repo: &Repo,
    config: &Config,
    objects: &Objects,
    index: &State,
    paths: impl Iterator<Item = &'a BStr>,
) -> Result<Vec<(Vec<u8>, PathBuf, bool)>, Error> {
    let system = system_config().map(|file| file.with_file_name("gitattributes"));
    let person = file_of_person(repo, config, "core.attributesFile", "attributes")?;
    let mut found = vec![];
    for file in [system, person].into_iter().flatten() {
        if let Some(bytes) = read(&file)? {
            found.push((bytes, file, true));
        }
    }
    // In this order, each folder comes after the ones above it.
    let mut folders = BTreeSet::from([b"".as_bstr()]);
    for path in paths {
        folders.extend(path.rfind_iter("/").map(|end| path[..=end].as_bstr()));
    }
    let mut known = HashMap::new();
    for folder in folders {
        let mut path = folder.to_owned();
        path.extend_from_slice(b".gitattributes");
        let at = rel(path.as_bstr())?;
        let file = at.under(&repo.workdir);
        let parent = at.as_path().parent().unwrap_or(Path::new(""));
        let has_folder = has_folder(&repo.workdir, parent, &mut known);
        // Like Git, it does not follow a link here.
        let bytes = if has_folder && fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            read(&file)?
        } else if let Some(entry) = index.entry_by_path(path.as_bstr()) {
            let mut buffer = vec![];
            objects.read(&entry.id, Kind::Blob, &mut buffer)?;
            Some(buffer)
        } else {
            None
        };
        found.extend(bytes.map(|bytes| (bytes, file, folder.is_empty())));
    }
    let file = repo.common_dir.join("info/attributes");
    if let Some(bytes) = read(&file)? {
        found.push((bytes, file, true));
    }
    Ok(found)
}

/// Compares the content of files with what the index has.
pub(crate) struct Compare<'a> {
    repo: &'a Repo,
    setup: &'a Setup,
    search: Search,
    names: MetadataCollection,
    filter: Outcome,
    /// Has no filter with a program, so it runs none.
    pipeline: Pipeline,
    /// Few files need it.
    objects: OnceCell<Objects>,
}

impl<'a> Compare<'a> {
    pub fn new(repo: &'a Repo, setup: &'a Setup) -> Result<Self, Error> {
        let mut names = MetadataCollection::default();
        let no_files = std::iter::empty::<PathBuf>();
        let mut search = Search::new_globals(no_files, &mut vec![], &mut names)?;
        for (bytes, file, macros) in &setup.attributes {
            let root = file.starts_with(&repo.workdir) && !file.starts_with(&repo.common_dir);
            let root = root.then_some(repo.workdir.as_path());
            search.add_patterns_buffer(bytes, file.clone(), root, &mut names, *macros)?;
        }
        let mut filter = Outcome::default();
        filter.initialize_with_selection(&names, ["filter"]);
        let options = Options {
            eol_config: setup.eol,
            crlf_roundtrip_check: CrlfRoundTripCheck::Skip,
            ..Default::default()
        };
        Ok(Self {
            repo,
            setup,
            search,
            names,
            filter,
            pipeline: Pipeline::new(Default::default(), setup.hash, options),
            objects: OnceCell::new(),
        })
    }

    /// `None` when the content is the same.
    fn entry(
        &mut self,
        entry: &Entry,
        path: &BStr,
        reason: Reason,
    ) -> Result<Option<ChangeKind>, Error> {
        let rel = rel(path)?;
        let file = rel.under(&self.repo.workdir);
        let same = if reason.is_link {
            fs::read_link(&file)
                .map_err(Error::from)
                .and_then(|target| Ok(self.hash(&bytes_of(&target)?)? == entry.id))
        } else if entry.mode == Mode::SYMLINK {
            self.hash_file(&file).map(|id| id == entry.id)
        } else {
            self.is_same(entry, path, &rel, &file, reason.is_recent)
        };
        Ok(match same {
            Ok(true) => None,
            Ok(false) => Some(ChangeKind::Modified),
            Err(_) => Some(ChangeKind::NotCompared),
        })
    }

    fn is_same(
        &mut self,
        entry: &Entry,
        path: &BStr,
        rel: &RelPath,
        file: &Path,
        is_recent: bool,
    ) -> Result<bool, Error> {
        if let Some(filter) = self.filter(path) {
            if filter == "lfs" {
                if let Some(same) = self.is_same_lfs(entry, file)? {
                    return Ok(same);
                }
            } else if self.setup.filters.contains(&filter) {
                // After a clone, many files are this new, and nobody changed them.
                if is_recent {
                    return Ok(true);
                }
                return Err(Error::NeedsFilter);
            }
        }
        let size = fs::symlink_metadata(file)?.len();
        // shortcut: over this size, no conversion applies, or the whole file would go to the memory. Convert
        // it in parts if someone has a text file this large with CRLF.
        if size > MAX_FILE_BYTES {
            return Ok(self.hash_file(file)? == entry.id);
        }
        match self.convert(Some(&entry.id), rel, file)? {
            ToGitOutcome::Unchanged(mut content) => {
                let kind = entry.id.kind();
                Ok(hash_stream(kind, &mut content, size)? == entry.id)
            }
            ToGitOutcome::Buffer(content) => {
                let id = gix::objs::compute_hash(entry.id.kind(), Kind::Blob, content);
                Ok(id.map_err(|e| Error::Other(e.to_string()))? == entry.id)
            }
            ToGitOutcome::Process(_) => Err(Error::NeedsFilter),
        }
    }

    /// The name of the filter that Git runs for a file.
    fn filter(&mut self, path: &BStr) -> Option<BString> {
        self.filter.initialize(&self.names);
        self.search
            .pattern_matching_relative_path(path, self.setup.case, None, &mut self.filter);
        match self.filter.iter_selected().next()?.assignment.state {
            StateRef::Value(name) => Some(name.as_bstr().to_owned()),
            _ => None,
        }
    }

    /// The content of a file as Git would keep it. `recorded` is what the index has.
    fn convert(
        &mut self,
        recorded: Option<&ObjectId>,
        rel: &RelPath,
        file: &Path,
    ) -> Result<ToGitOutcome<'_, fs::File>, Error> {
        let (repo, hash, objects) = (self.repo, self.setup.hash, &self.objects);
        let (search, names, case) = (&self.search, &self.names, self.setup.case);
        let converted = self.pipeline.convert_to_git(
            fs::File::open(file)?,
            rel.as_path(),
            &mut |path, found| {
                found.initialize(names);
                search.pattern_matching_relative_path(path, case, None, found);
            },
            &mut |buffer| {
                let Some(id) = recorded else {
                    return Ok(None);
                };
                let blob = opened(objects, repo, hash)
                    .and_then(|objects| objects.read(id, Kind::Blob, buffer).map(|_| ()));
                blob.map(Some).map_err(gix::Error::from_error)
            },
        );
        converted.map_err(|e| Error::Other(e.to_string()))
    }

    /// The same, in memory. A file of Git LFS gives its pointer, like in Git.
    pub fn content(
        &mut self,
        recorded: Option<&ObjectId>,
        path: &BStr,
        limit: u64,
    ) -> Result<Vec<u8>, Error> {
        let rel = rel(path)?;
        let file = rel.under(&self.repo.workdir);
        let size = fs::symlink_metadata(&file)?.len();
        if let Some(filter) = self.filter(path) {
            if filter == "lfs" {
                if let Some(id) = recorded
                    && self.is_pointer(id)?
                {
                    if size <= MAX_POINTER_BYTES {
                        let content = fs::read(&file)?;
                        if pointer(&content).is_some() {
                            return Ok(content);
                        }
                    }
                    let hash = sha256(&file)?;
                    return Ok(format!("{POINTER}oid sha256:{hash}\nsize {size}\n").into());
                }
            } else if self.setup.filters.contains(&filter) {
                return Err(Error::NeedsFilter);
            }
        }
        check_size(size, limit)?;
        match self.convert(recorded, &rel, &file)? {
            ToGitOutcome::Unchanged(content) => {
                let mut bytes = vec![];
                // The file can grow after the check above.
                content.take(limit + 1).read_to_end(&mut bytes)?;
                check_size(bytes.len() as u64, limit)?;
                Ok(bytes)
            }
            ToGitOutcome::Buffer(content) => Ok(content.to_vec()),
            ToGitOutcome::Process(_) => Err(Error::NeedsFilter),
        }
    }

    fn is_pointer(&self, id: &ObjectId) -> Result<bool, Error> {
        let mut buffer = vec![];
        let objects = opened(&self.objects, self.repo, self.setup.hash)?;
        Ok(pointer(objects.read(id, Kind::Blob, &mut buffer)?).is_some())
    }

    /// The index has a pointer with the size and the hash of the real file, so the LFS program is not
    /// needed. `None` if it is not a pointer.
    fn is_same_lfs(&mut self, entry: &Entry, file: &Path) -> Result<Option<bool>, Error> {
        let mut buffer = vec![];
        let objects = opened(&self.objects, self.repo, self.setup.hash)?;
        let blob = objects.read(&entry.id, Kind::Blob, &mut buffer)?;
        let Some((hash, size)) = pointer(blob) else {
            return Ok(None);
        };
        let now = fs::symlink_metadata(file)?.len();
        // The content was not downloaded.
        if now == blob.len() as u64 && self.hash_file(file)? == entry.id {
            return Ok(Some(true));
        }
        if now != size {
            return Ok(Some(false));
        }
        let now = sha256(file)?;
        Ok(Some(ObjectId::from_hex(hash.as_bytes()).ok() == Some(now)))
    }

    fn hash(&self, content: &[u8]) -> Result<ObjectId, Error> {
        gix::objs::compute_hash(self.setup.hash, Kind::Blob, content)
            .map_err(|e| Error::Other(e.to_string()))
    }

    fn hash_file(&self, file: &Path) -> Result<ObjectId, Error> {
        let mut file = fs::File::open(file)?;
        let size = file.metadata()?.len();
        hash_stream(self.setup.hash, &mut file, size)
    }
}

fn opened<'a>(
    objects: &'a OnceCell<Objects>,
    repo: &Repo,
    hash: gix::hash::Kind,
) -> Result<&'a Objects, Error> {
    if objects.get().is_none() {
        let _ = objects.set(Objects::open(repo, hash)?);
    }
    Ok(objects.get().unwrap())
}

fn hash_stream(
    kind: gix::hash::Kind,
    content: &mut dyn Read,
    size: u64,
) -> Result<ObjectId, Error> {
    let (progress, stop) = (&mut gix::progress::Discard, AtomicBool::new(false));
    gix::objs::compute_stream_hash(kind, Kind::Blob, content, size, progress, &stop)
        .map_err(|e| Error::Other(e.to_string()))
}

fn sha256(file: &Path) -> Result<ObjectId, Error> {
    let mut hasher = gix::hash::hasher(gix::hash::Kind::Sha256);
    let (mut content, mut part) = (fs::File::open(file)?, vec![0; 1 << 18]);
    loop {
        match content.read(&mut part)? {
            0 => break,
            n => hasher.update(&part[..n]),
        }
    }
    let hash = hasher.try_finalize();
    hash.map_err(|e| Error::Other(e.to_string()))
}

/// How a pointer of Git LFS starts.
const POINTER: &str = "version https://git-lfs.github.com/spec/v1\n";
const MAX_POINTER_BYTES: u64 = 1024;

/// The hash and the size in a pointer of Git LFS.
fn pointer(blob: &[u8]) -> Option<(&str, u64)> {
    if blob.len() as u64 > MAX_POINTER_BYTES {
        return None;
    }
    let lines = std::str::from_utf8(blob).ok()?.strip_prefix(POINTER)?;
    let get = |key| lines.lines().find_map(|line| line.strip_prefix(key));
    Some((get("oid sha256:")?, get("size ")?.parse().ok()?))
}

fn untracked(
    root: &Path,
    rules: &Rc<Rules>,
    case: Case,
    index: &State,
    found: &mut Found,
) -> Result<(), Error> {
    let fold = case == Case::Fold;
    let names = fold.then(|| index.prepare_icase_backing());
    // shortcut: a tracked file whose name on disk has another Unicode form also shows as untracked. Compare
    // the composed names if someone has it.
    let entry = |path: &BStr| match &names {
        Some(names) => index.entry_by_path_icase(path, true, names),
        None => index
            .entry_range(path)
            .map(|range| index.entry(range.start)),
    };
    let has_inside = |path: &BStr| match &names {
        Some(names) => index.path_is_directory_icase(path, true, names),
        None => index.path_is_directory(path),
    };
    let mut todo = vec![(found.prefix.to_owned(), root.to_path_buf(), rules.clone())];
    while let Some((prefix, folder, rules)) = todo.pop() {
        // One that cannot be read is left out: the tree shows its error.
        let Ok(items) = fs::read_dir(&folder) else {
            continue;
        };
        let mut entries = vec![];
        for item in items.flatten() {
            let name = item.file_name();
            let Ok(kind) = item.file_type() else {
                continue;
            };
            let is_git = name == ".git" || fold && name.eq_ignore_ascii_case(".git");
            if !is_git && (kind.is_dir() || kind.is_file() || kind.is_symlink()) {
                entries.push((name, kind.is_dir()));
            }
        }
        let names = entries.iter().map(|(name, is_dir)| (&**name, *is_dir));
        let ignored = rules.ignored(&folder, names)?;
        for ((name, is_dir), ignored) in entries.into_iter().zip(ignored) {
            let mut path = prefix.clone();
            path.extend_from_slice(&bytes_of(name.as_ref())?);
            let tracked = entry(path.as_bstr());
            if ignored || tracked.is_some_and(|e| !is_dir || e.mode == Mode::COMMIT) {
                continue;
            }
            if !is_dir {
                found.add(Group::Unstaged, ChangeKind::Untracked, path.as_bstr())?;
                continue;
            }
            let folder = folder.join(&name);
            if !has_inside(path.as_bstr()) && !matches!(repo_at(&folder), Ok(None)) {
                found.add(Group::Unstaged, ChangeKind::Untracked, path.as_bstr())?;
                found.changes.last_mut().unwrap().0.is_folder = true;
                continue;
            }
            let rules = rules.enter(&folder)?;
            path.push(b'/');
            todo.push((path, folder, rules));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_in_the_index_never_leaves_the_project() {
        for path in [
            "../x",
            "a/../../x",
            "/etc/x",
            "//192.0.2.1/share",
            "a//b",
            "",
            ".git/config",
        ] {
            assert_eq!(rel(path.into()), Err(Error::Outside), "{path}");
        }
        assert_eq!(
            rel("a/b c/ç.txt".into()).unwrap().to_string(),
            "a/b c/ç.txt"
        );
        if cfg!(windows) {
            for path in [r"\\192.0.2.1\share", "C:/x", "C:x", "a:b"] {
                assert_eq!(rel(path.into()), Err(Error::Outside), "{path}");
            }
        }
    }

    #[test]
    fn reads_only_whole_pointers() {
        let text = "version https://git-lfs.github.com/spec/v1\noid sha256:ab\nsize 12\n";
        assert_eq!(pointer(text.as_bytes()), Some(("ab", 12)));
        assert_eq!(pointer(&text.as_bytes()[..60]), None);
        assert_eq!(pointer(b"size 12\noid sha256:ab\n"), None);
    }
}
