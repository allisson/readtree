//! The current branch and what Git ignores (docs/spec.md, sections 4.2, 4.4 and 5).
//!
//! It reads only the files it needs, instead of opening the repository with `gix`: a `.git` that came with
//! the project can name another computer in many places, and each path is checked here before it is used.

use crate::objects::Objects;
use crate::path::{is_remote, local};
use crate::{Entry, Error, Kind, LARGE_FILE_BYTES, reftable};
use gix::ObjectId;
use gix::bstr::{BStr, BString, ByteSlice};
use gix::config::{File, Source, file::Metadata, file::includes, file::init};
use gix::glob::pattern::Case;
use gix::ignore::{Search, search::Ignore};
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Where a repository is now (docs/spec.md, G2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Branch(String),
    /// A branch without commits, as in a new repository.
    NoCommits(String),
    /// A commit, and not a branch. The start of its hash.
    Detached(String),
}

/// A branch, on this computer or as another one had it the last time, a tag, or a commit by its hash. It comes only
/// from the lists of the core, so its full name has no `..`, drive or `\`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch(BString);

impl Branch {
    pub fn is_tag(&self) -> bool {
        self.0.starts_with(TAG)
    }

    /// The name of any other one starts with `refs/`.
    pub fn is_commit(&self) -> bool {
        !self.0.starts_with(b"refs/")
    }

    pub(crate) fn of_commit(id: ObjectId) -> Self {
        Self(id.to_string().into())
    }
}

/// Its name, as `git branch --all` and `git tag` write it. Of a commit, the start of its hash.
impl fmt::Display for Branch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_commit() {
            return write!(f, "{}", self.0[..self.0.len().min(7)].to_str_lossy());
        }
        let short = [LOCAL, REMOTE, TAG]
            .iter()
            .find_map(|p| self.0.strip_prefix(*p));
        write!(f, "{}", short.unwrap_or(&self.0).to_str_lossy())
    }
}

const LOCAL: &[u8] = b"refs/heads/";
const REMOTE: &[u8] = b"refs/remotes/";
const TAG: &[u8] = b"refs/tags/";

pub(crate) struct Repo {
    /// The folder with the `.git` entry.
    pub workdir: PathBuf,
    pub git_dir: PathBuf,
    /// Different from `git_dir` in a worktree: the configuration, the objects and `info` are here.
    pub common_dir: PathBuf,
}

/// The repository of a folder, read once for all the folders inside it.
pub(crate) struct Opened {
    pub repo: Repo,
    pub config: File,
    pub case: Case,
    /// Read only when a rule matches something.
    index: OnceCell<Result<Option<gix::index::File>, Error>>,
}

/// The rules that apply inside one folder.
pub(crate) struct Rules {
    pub opened: Rc<Opened>,
    /// The ones that the folder itself adds. They win over the ones above.
    own: Search,
    above: Option<Rc<Rules>>,
    /// The folder is ignored. Git does not look inside it, so no rule there can bring a file back.
    all: bool,
}

/// Marks the entries of `folder` that Git ignores. After an error or without Git, none is marked.
pub(crate) fn mark_ignored(folder: &Path, entries: &mut [Entry]) -> Result<(), Error> {
    let Some(rules) = Rules::of(folder)? else {
        return Ok(());
    };
    let names = entries
        .iter()
        .map(|e| (e.path.file_name(), e.kind == Kind::Folder));
    let ignored = rules.ignored(folder, names)?;
    for (entry, ignored) in entries.iter_mut().zip(ignored) {
        entry.ignored = ignored;
    }
    Ok(())
}

impl Rules {
    /// Reads the repository of `folder`: the nearest one, so a repository inside another follows its own
    /// rules. `None` without Git.
    pub(crate) fn of(folder: &Path) -> Result<Option<Rc<Self>>, Error> {
        let Some(repo) = find(folder)? else {
            return Ok(None);
        };
        let config = local_config(&repo)?;
        let case = match config.boolean("core.ignoreCase") {
            Ok(Some(true)) => Case::Fold,
            _ => Case::Sensitive,
        };

        let mut own = Search::default();
        let mut add = |file: &Path| -> Result<(), Error> {
            let bytes = read(file)?.unwrap_or_default();
            Ok(own.add_patterns_buffer(&bytes, file, None, Ignore::default())?)
        };
        // The last rule that matches wins, so the order goes from the weakest file to the strongest.
        if let Some(file) = file_of_person(&repo, &config, "core.excludesFile", "ignore")? {
            add(&file)?;
        }
        add(&repo.common_dir.join("info/exclude"))?;

        let mut dir = repo.workdir.clone();
        add_gitignore(&mut own, &dir, &repo.workdir)?;
        let inside = folder.strip_prefix(&dir).unwrap_or(Path::new(""));
        let mut rules = Rc::new(Self {
            opened: Rc::new(Opened {
                repo,
                config,
                case,
                index: OnceCell::new(),
            }),
            own,
            above: None,
            all: false,
        });
        for name in inside {
            dir.push(name);
            rules = rules.enter(&dir)?;
        }
        Ok(Some(rules))
    }

    /// The rules of a folder directly inside this one, in the same repository.
    pub(crate) fn enter(self: &Rc<Self>, folder: &Path) -> Result<Rc<Self>, Error> {
        if self.all {
            return Ok(self.clone());
        }
        let workdir = &self.opened.repo.workdir;
        let path = bytes_of(folder.strip_prefix(workdir).unwrap_or(folder))?;
        let all = self.is_match(path.as_bstr(), true);
        let mut own = Search::default();
        if !all && !add_gitignore(&mut own, folder, workdir)? {
            return Ok(self.clone());
        }
        Ok(Rc::new(Self {
            opened: self.opened.clone(),
            own,
            above: Some(self.clone()),
            all,
        }))
    }

    /// Which of the names in `folder` are ignored. The flag of each one says that it is a folder.
    pub(crate) fn ignored<'a>(
        &self,
        folder: &Path,
        names: impl Iterator<Item = (&'a OsStr, bool)>,
    ) -> Result<Vec<bool>, Error> {
        let Opened {
            repo,
            config,
            index: tracked,
            ..
        } = &*self.opened;
        let mut prefix = bytes_of(folder.strip_prefix(&repo.workdir).unwrap_or(folder))?;
        if !prefix.is_empty() {
            prefix.push(b'/');
        }
        names
            .map(|(name, is_folder)| {
                let mut path = prefix.clone();
                path.extend_from_slice(&bytes_of(name.as_ref())?);
                let path = path.as_bstr();
                if !self.all && !self.is_match(path, is_folder) {
                    return Ok(false);
                }
                // shortcut: names are compared byte by byte. A tracked file whose name on disk differs in
                // case or in Unicode form from the index would show as ignored, if a rule also matches it.
                match tracked.get_or_init(|| index(repo, config)) {
                    Ok(index) => Ok(!index.as_ref().is_some_and(|i| {
                        i.entry_range(path).is_some() || i.path_is_directory(path)
                    })),
                    Err(e) => Err(e.clone()),
                }
            })
            .collect()
    }

    fn is_match(&self, path: &BStr, folder: bool) -> bool {
        std::iter::successors(Some(self), |rules| rules.above.as_deref())
            .find_map(|rules| {
                let case = self.opened.case;
                rules
                    .own
                    .pattern_matching_relative_path(path, Some(folder), case)
            })
            .is_some_and(|m| !m.pattern.is_negative())
    }
}

/// Adds the rules in the `.gitignore` of `folder`, and says if there is one.
fn add_gitignore(rules: &mut Search, folder: &Path, workdir: &Path) -> Result<bool, Error> {
    let file = folder.join(".gitignore");
    // Like Git, it does not follow a link here.
    if !fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
        return Ok(false);
    }
    let bytes = read(&file)?.unwrap_or_default();
    rules.add_patterns_buffer(&bytes, &file, Some(workdir), Ignore::default())?;
    Ok(true)
}

/// The path as Git writes it, with `/` on every system.
pub(crate) fn bytes_of(path: &Path) -> Result<BString, Error> {
    let bytes = gix::path::into_bstr(path).map_err(|e| Error::Other(e.to_string()))?;
    Ok(gix::path::to_unix_separators_on_windows(bytes).into_owned())
}

/// The nearest repository, from `folder` up. It may be above the project (docs/spec.md, section 5).
pub(crate) fn find(folder: &Path) -> Result<Option<Repo>, Error> {
    let found = folder.ancestors().find_map(|dir| repo_at(dir).transpose());
    found.transpose()
}

/// The repository with its `.git` in this folder, and not above it.
pub(crate) fn repo_at(workdir: &Path) -> Result<Option<Repo>, Error> {
    let dot_git = workdir.join(".git");
    if fs::symlink_metadata(&dot_git).is_err() {
        return Ok(None);
    }
    let dot_git = local(&dot_git)?;
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        let target = read(&dot_git)?;
        let Some(target) = target.and_then(|b| b.strip_prefix(b"gitdir: ").map(join_to(workdir)))
        else {
            return Ok(None);
        };
        target?
    };
    // It may be a link to another computer, so asking the system about it is not enough.
    match local(&git_dir.join("HEAD")) {
        Ok(head) if head.is_file() => {}
        Err(Error::Outside) => return Err(Error::Outside),
        _ => return Ok(None),
    }
    let common_dir = match read(&git_dir.join("commondir"))? {
        Some(target) => join_to(&git_dir)(&target)?,
        None => git_dir.clone(),
    };
    Ok(Some(Repo {
        workdir: workdir.to_path_buf(),
        git_dir,
        common_dir,
    }))
}

/// The configuration of the repository.
pub(crate) fn local_config(repo: &Repo) -> Result<File, Error> {
    // shortcut: files that the repository configuration includes are not read. Check each of their paths
    // here if someone sets `core.excludesFile` that way.
    let parse = |bytes: &[u8]| {
        let meta = Metadata::from(Source::Local);
        File::from_bytes_no_includes(bytes, meta, Default::default())
            .map_err(|e| Error::Other(e.to_string()))
    };
    let mut bytes = read(&repo.common_dir.join("config"))?.unwrap_or_default();
    let config = parse(&bytes)?;
    if !matches!(config.boolean("extensions.worktreeConfig"), Ok(Some(true))) {
        return Ok(config);
    }
    // The worktree has its own, which wins.
    let own = read(&repo.git_dir.join("config.worktree"))?.unwrap_or_default();
    bytes.push(b'\n');
    bytes.extend(own);
    parse(&bytes)
}

/// Where the repository of `folder` is now. `None` without Git.
pub(crate) fn head(folder: &Path) -> Result<Option<Head>, Error> {
    /// Git may show more, when two commits start with the same ones.
    const SHORT: usize = 7;
    let Some(repo) = find(folder)? else {
        return Ok(None);
    };
    Ok(Some(match head_of(&repo)? {
        Target::Commit(id) => Head::Detached(id.to_hex_with_len(SHORT).to_string()),
        Target::Name(name) => {
            let short = name.strip_prefix(LOCAL).unwrap_or(&name);
            let short = short.to_str_lossy().into_owned();
            match commit_of(&repo, name)? {
                Some(_) => Head::Branch(short),
                None => Head::NoCommits(short),
            }
        }
    }))
}

/// The commit where the repository is now. `None` without commits.
pub(crate) fn head_commit(repo: &Repo) -> Result<Option<ObjectId>, Error> {
    match head_of(repo)? {
        Target::Commit(id) => Ok(Some(id)),
        Target::Name(name) => commit_of(repo, name),
    }
}

/// What `HEAD` or a branch has inside.
pub(crate) enum Target {
    Commit(ObjectId),
    /// The full name of a branch, with no `..`, drive or `\`, so it stays in the folder of the repository.
    Name(BString),
}

/// Whether the references are in tables. If not, each one is in a file or in `packed-refs`.
fn has_tables(repo: &Repo) -> Result<bool, Error> {
    match local_config(repo)?.string("extensions.refStorage") {
        None => Ok(false),
        Some(format) if format.eq_ignore_ascii_case(b"files") => Ok(false),
        Some(format) if format.eq_ignore_ascii_case(b"reftable") => Ok(true),
        // It may also name another folder for them.
        Some(_) => Err(Error::UnsupportedRepository),
    }
}

fn head_of(repo: &Repo) -> Result<Target, Error> {
    if has_tables(repo)? {
        // The `HEAD` file has a name that is not valid, for the programs that do not know the format.
        return reftable::find(&repo.git_dir, b"HEAD")?.ok_or(Error::NotFound);
    }
    target(&read(&repo.git_dir.join("HEAD"))?.ok_or(Error::NotFound)?)
}

fn target(content: &[u8]) -> Result<Target, Error> {
    let content = content.trim();
    match content.strip_prefix(b"ref:") {
        Some(name) => name_target(name.trim()),
        None => ObjectId::from_hex(content)
            .map(Target::Commit)
            .map_err(|_| Error::Other("a reference is not valid".into())),
    }
}

pub(crate) fn name_target(name: &[u8]) -> Result<Target, Error> {
    gix::validate::reference::name(name.as_bstr())
        .map(|name| Target::Name(name.to_owned()))
        .map_err(|e| Error::Other(e.to_string()))
}

/// Git keeps a branch in a file of its own, in a list with the others or in tables.
fn commit_of(repo: &Repo, mut name: BString) -> Result<Option<ObjectId>, Error> {
    let has_tables = has_tables(repo)?;
    // A name may lead to another. Git has the same limit.
    for _ in 0..5 {
        if has_tables {
            match reftable::find(&repo.common_dir, &name)? {
                Some(Target::Name(next)) => name = next,
                Some(Target::Commit(id)) => return Ok(Some(id)),
                None => return Ok(None),
            }
            continue;
        }
        let file = gix::path::from_bstr(name.as_bstr()).map_err(|_| Error::UnsupportedEncoding)?;
        match read(&repo.common_dir.join(file)) {
            // A folder with the name of the branch has other branches.
            Ok(None) | Err(Error::NotAFile) => {}
            found => match target(&found?.unwrap_or_default())? {
                Target::Commit(id) => return Ok(Some(id)),
                Target::Name(next) => {
                    name = next;
                    continue;
                }
            },
        }
        let packed = read(&repo.common_dir.join("packed-refs"))?.unwrap_or_default();
        let mut lines = packed.lines().filter_map(|line| line.split_once_str(" "));
        let id = lines.find(|(_, n)| *n == name.as_slice());
        return Ok(id.and_then(|(id, _)| ObjectId::from_hex(id).ok()));
    }
    Err(Error::LinkCycle)
}

/// The branches of this computer by name, then the ones of others, and then the tags. None without Git.
pub(crate) fn branches(folder: &Path) -> Result<Vec<Branch>, Error> {
    let Some(repo) = find(folder)? else {
        return Ok(vec![]);
    };
    let mut names = BTreeSet::new();
    if has_tables(&repo)? {
        names.extend(reftable::names(&repo.common_dir)?);
    } else {
        let packed = read(&repo.common_dir.join("packed-refs"))?.unwrap_or_default();
        let lines = packed.lines().filter_map(|line| line.split_once_str(" "));
        names.extend(lines.map(|(_, name)| BString::from(name)));
        let mut todo = vec![];
        for start in ["refs/heads", "refs/remotes", "refs/tags"] {
            let dir = repo.common_dir.join(start);
            match local(&dir) {
                Err(Error::NotFound | Error::NotAFolder) => {}
                real if real.as_ref() == Ok(&dir) => todo.push(dir),
                // A link may lead to the whole disk.
                real => return Err(real.err().unwrap_or(Error::Outside)),
            }
        }
        while let Some(dir) = todo.pop() {
            for item in fs::read_dir(dir)? {
                let item = item?;
                let (path, kind) = (item.path(), item.file_type()?);
                if kind.is_dir() {
                    todo.push(path);
                } else if kind.is_file() {
                    names.insert(bytes_of(
                        path.strip_prefix(&repo.common_dir).unwrap_or(&path),
                    )?);
                }
            }
        }
    }
    let is_branch = |name: &BString| {
        // `HEAD` there is another name of one of the others.
        let is_remote = name.starts_with(REMOTE) && !name.ends_with(b"/HEAD");
        // Git also has files that are not references there, such as `main.lock`.
        (name.starts_with(LOCAL) || is_remote || name.starts_with(TAG)) && name_target(name).is_ok()
    };
    Ok(names.into_iter().filter(is_branch).map(Branch).collect())
}

/// The last commit of a branch, the one of a tag, or the commit itself.
pub(crate) fn branch_commit(
    repo: &Repo,
    objects: &Objects,
    branch: &Branch,
) -> Result<ObjectId, Error> {
    if branch.is_commit() {
        return objects.tagged(ObjectId::from_hex(&branch.0).map_err(|_| Error::NotFound)?);
    }
    let id = commit_of(repo, branch.0.clone())?.ok_or(Error::NotFound)?;
    match branch.is_tag() {
        true => objects.tagged(id),
        false => Ok(id),
    }
}

/// The folder of the nearest repository, from `folder` up.
pub(crate) fn workdir(folder: &Path) -> Result<Option<PathBuf>, Error> {
    Ok(find(folder)?.map(|repo| repo.workdir))
}

/// Turns the content of a file that names a folder into the real path of that folder.
pub(crate) fn join_to(base: &Path) -> impl Fn(&[u8]) -> Result<PathBuf, Error> {
    move |target| {
        let target = gix::path::from_byte_slice(target.trim_end())
            .map_err(|_| Error::UnsupportedEncoding)?;
        if is_remote(target) {
            return Err(Error::Outside);
        }
        local(&base.join(target))
    }
}

/// `None` when the file does not exist.
pub(crate) fn read(file: &Path) -> Result<Option<Vec<u8>>, Error> {
    let real = match local(file) {
        Err(Error::NotFound | Error::NotAFolder) => return Ok(None),
        real => real?,
    };
    // Checked before opening, because opening a pipe waits for someone to write to it.
    if !fs::symlink_metadata(&real)?.is_file() {
        return Err(Error::NotAFile);
    }
    let mut bytes = vec![];
    fs::File::open(real)?
        .take(LARGE_FILE_BYTES)
        .read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

/// The configuration of the person and of the system.
pub(crate) fn global_config(repo: &Repo) -> Result<File, Error> {
    let env = &mut |name: &str| std::env::var_os(name);
    let home = gix::path::env::home_dir();
    let sources = [
        (Source::System, system_config()),
        (Source::Git, Source::Git.storage_location(env)),
        (Source::User, Source::User.storage_location(env)),
    ];
    let files = sources
        .into_iter()
        .filter(|(_, path)| path.as_ref().is_some_and(|p| p.is_file()))
        .map(|(source, path)| Metadata {
            path,
            ..Metadata::from(source)
        });
    let paths = gix::config::path::interpolate::Context {
        home_dir: home.as_deref(),
        ..Default::default()
    };
    let conditions = includes::conditional::Context {
        git_dir: Some(&repo.git_dir),
        branch_name: None,
    };
    let options = init::Options {
        includes: includes::Options::follow(paths, conditions),
        ..Default::default()
    };
    let config =
        File::from_paths_metadata(files, options).map_err(|e| Error::Other(e.to_string()))?;
    Ok(config.unwrap_or_default())
}

/// The file in `key`, such as `core.excludesFile`, or the one with this name in the `git` folder of the
/// configuration of the person.
pub(crate) fn file_of_person(
    repo: &Repo,
    local_config: &File,
    key: &str,
    name: &str,
) -> Result<Option<PathBuf>, Error> {
    let global;
    let mut value = local_config.path(key);
    let from_project = value.is_some();
    if value.is_none() {
        global = global_config(repo)?;
        value = global.path(key);
    }
    let Some(value) = value else {
        return Ok(gix::path::env::xdg_config(name, &mut |name| {
            std::env::var_os(name)
        }));
    };
    if value.is_empty() {
        return Ok(None);
    }
    place_of(repo, value, from_project).map(Some)
}

/// The path that a value of the configuration names. A relative one starts at the folder of the repository.
fn place_of(repo: &Repo, value: gix::config::Path, from_project: bool) -> Result<PathBuf, Error> {
    let home = gix::path::env::home_dir();
    let file = value
        .interpolate(gix::config::path::interpolate::Context {
            home_dir: home.as_deref(),
            ..Default::default()
        })
        .map_err(|e| Error::Other(e.to_string()))?;
    if from_project && is_remote(&file) {
        return Err(Error::Outside);
    }
    Ok(repo.workdir.join(file))
}

/// The commits that `git blame` skips (docs/spec.md, L5).
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Ignored {
    /// One may be a tag, which stands for its commit.
    pub ids: HashSet<ObjectId>,
    /// Some file with them could not be used.
    pub is_partial: bool,
}

/// Reads the files that `blame.ignoreRevsFile` names, and the one that Git reads without it.
pub(crate) fn ignored_commits(repo: &Repo, local_config: &File) -> Ignored {
    const KEY: &str = "blame.ignoreRevsFile";
    let mut ignored = Ignored::default();
    let global = global_config(repo).unwrap_or_else(|_| {
        ignored.is_partial = true;
        File::default()
    });
    let mut files = vec![];
    // Since version 2.98. Like Git, it does not follow a link here.
    let first = repo.workdir.join(".git-blame-ignore-revs");
    if fs::symlink_metadata(&first).is_ok_and(|m| m.is_file()) {
        files.push((Ok(first), true, false));
    }
    for (config, from_project) in [(&global, false), (local_config, true)] {
        for value in config.strings(KEY).unwrap_or_default() {
            let value = gix::config::Path::from(value);
            if value.is_empty() {
                files.clear();
                continue;
            }
            let is_optional = value.is_optional;
            files.push((
                place_of(repo, value, from_project),
                from_project,
                is_optional,
            ));
        }
    }
    let kind = hash_kind(local_config);
    for (file, from_project, is_optional) in files {
        match file.and_then(|file| ids_in(repo, &file, from_project, kind)) {
            Ok(Some(ids)) => ignored.ids.extend(ids),
            Ok(None) if is_optional => {}
            _ => ignored.is_partial = true,
        }
    }
    ignored
}

/// `None` when the file does not exist.
fn ids_in(
    repo: &Repo,
    file: &Path,
    from_project: bool,
    kind: gix::hash::Kind,
) -> Result<Option<Vec<ObjectId>>, Error> {
    /// Some 25,000 commits.
    const MAX_BYTES: usize = 1024 * 1024;
    // The person may name any file, but one in the repository, as with a relative path, comes from the project.
    if from_project || file.starts_with(&repo.workdir) {
        let real = match local(file) {
            Err(Error::NotFound | Error::NotAFolder) => return Ok(None),
            real => real?,
        };
        if !real.starts_with(local(&repo.workdir)?) {
            return Err(Error::Outside);
        }
    }
    let Some(bytes) = read(file)? else {
        return Ok(None);
    };
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge(bytes.len() as u64));
    }
    let lines = bytes.lines().map(|line| {
        let end = line.find_byte(b'#').unwrap_or(line.len());
        line[..end].trim()
    });
    let ids = lines.filter(|line| !line.is_empty()).map(|line| {
        let id = ObjectId::from_hex(line).ok().filter(|id| id.kind() == kind);
        id.ok_or_else(|| Error::Other("a line is not the hash of a commit".into()))
    });
    ids.collect::<Result<_, _>>().map(Some)
}

/// Where the installed Git keeps the system configuration, found from the place of its program. `gix` may
/// run `git` to answer this, and Readtree never does.
pub(crate) fn system_config() -> Option<PathBuf> {
    if let Some(file) = std::env::var_os("GIT_CONFIG_SYSTEM") {
        return Some(file.into());
    }
    let program = std::env::split_paths(&std::env::var_os("PATH")?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(format!("git{}", std::env::consts::EXE_SUFFIX)))
        .find_map(|program| program.canonicalize().ok())?;
    let mut near = program.ancestors().map(|dir| dir.join("etc/gitconfig"));
    near.find(|file| file.is_file())
}

/// The list of tracked files. `None` in a repository where nothing was added yet.
pub(crate) fn index(repo: &Repo, local_config: &File) -> Result<Option<gix::index::File>, Error> {
    let file = match local(&repo.git_dir.join("index")) {
        Err(Error::NotFound) => return Ok(None),
        file => file?,
    };
    // An index may be split in two files, and `gix` opens the second one by itself.
    for item in fs::read_dir(&repo.git_dir)? {
        let item = item?;
        let shared = item
            .file_name()
            .to_string_lossy()
            .starts_with("sharedindex.");
        if shared && !item.file_type()?.is_file() {
            return Err(Error::NotAFile);
        }
    }
    if !fs::symlink_metadata(&file)?.is_file() {
        return Err(Error::NotAFile);
    }
    gix::index::File::at(file, hash_kind(local_config), false, Default::default())
        .map(Some)
        .map_err(|e| Error::Other(e.to_string()))
}

/// Which hash names the objects of the repository.
pub(crate) fn hash_kind(local_config: &File) -> gix::hash::Kind {
    let format = local_config.string("extensions.objectFormat");
    match format.is_some_and(|f| f.eq_ignore_ascii_case(b"sha256")) {
        true => gix::hash::Kind::Sha256,
        false => gix::hash::Kind::Sha1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On Windows, one disk call with these paths already connects to the other computer.
    #[test]
    fn git_data_that_names_another_computer_is_refused() {
        let base = std::env::temp_dir().join(format!("readtree-git-{}", std::process::id()));
        let share = "//192.0.2.1/share";
        for (file, text) in [
            (".git", format!("gitdir: {share}")),
            (".git/commondir", share.to_string()),
            (".git/config", format!("[core]\nexcludesFile = {share}/x")),
        ] {
            let _ = fs::remove_dir_all(&base);
            let file = base.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            if text.starts_with("gitdir") {
                fs::write(file, text).unwrap();
            } else {
                fs::write(file.with_file_name("HEAD"), "ref: refs/heads/main\n").unwrap();
                fs::write(file, text).unwrap();
            }
            let result = mark_ignored(&base, &mut []);
            fs::remove_dir_all(&base).unwrap();
            assert_eq!(result, Err(Error::Outside));
        }
    }

    #[test]
    fn a_head_that_is_not_valid_is_refused() {
        let base = std::env::temp_dir().join(format!("readtree-head-{}", std::process::id()));
        fs::create_dir_all(base.join(".git")).unwrap();
        for text in [
            "",
            "abc1234",
            "ref:",
            "ref: refs/heads/../../../secret",
            "ref: //192.0.2.1/share",
            r"ref: \\192.0.2.1\share",
            "ref: C:/secret",
            "ref: refs/heads/.invalid",
        ] {
            fs::write(base.join(".git/HEAD"), text).unwrap();
            assert!(matches!(head(&base), Err(Error::Other(_))), "{text}");
        }
        fs::remove_dir_all(&base).unwrap();
    }
}
