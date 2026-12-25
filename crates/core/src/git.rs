//! The current branch and what Git ignores (docs/spec.md, sections 4.2, 4.4 and 5).
//!
//! It reads only the files it needs, instead of opening the repository with `gix`: a `.git` that came with
//! the project can name another computer in many places, and each path is checked here before it is used.

use crate::path::{is_remote, local};
use crate::{Entry, Error, Kind, LARGE_FILE_BYTES};
use gix::bstr::{BStr, BString, ByteSlice};
use gix::config::{File, Source, file::Metadata, file::includes, file::init};
use gix::glob::pattern::Case;
use gix::ignore::{Search, search::Ignore};
use std::cell::OnceCell;
use std::ffi::OsStr;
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

struct Repo {
    /// The folder with the `.git` entry.
    workdir: PathBuf,
    git_dir: PathBuf,
    /// Different from `git_dir` in a worktree: the configuration and `info/exclude` are here.
    common_dir: PathBuf,
}

/// The repository of a folder, read once for all the folders inside it.
struct Opened {
    repo: Repo,
    config: File,
    case: Case,
    /// Read only when a rule matches something.
    index: OnceCell<Result<Option<gix::index::File>, Error>>,
}

/// The rules that apply inside one folder.
pub(crate) struct Rules {
    opened: Rc<Opened>,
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
        let config = read(&repo.common_dir.join("config"))?.unwrap_or_default();
        // shortcut: files that the repository configuration includes are not read. Check each of their paths
        // here if someone sets `core.excludesFile` that way.
        let meta = Metadata::from(Source::Local);
        let config = File::from_bytes_no_includes(&config, meta, Default::default())
            .map_err(|e| Error::Other(e.to_string()))?;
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
        if let Some(file) = excludes_file(&repo, &config)? {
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
fn bytes_of(path: &Path) -> Result<BString, Error> {
    let bytes = gix::path::into_bstr(path).map_err(|e| Error::Other(e.to_string()))?;
    Ok(gix::path::to_unix_separators_on_windows(bytes).into_owned())
}

/// The nearest repository, from `folder` up. It may be above the project (docs/spec.md, section 5).
fn find(folder: &Path) -> Result<Option<Repo>, Error> {
    for workdir in folder.ancestors() {
        let dot_git = workdir.join(".git");
        if fs::symlink_metadata(&dot_git).is_err() {
            continue;
        }
        let dot_git = local(&dot_git)?;
        let git_dir = if dot_git.is_dir() {
            dot_git
        } else {
            let Some(target) =
                read(&dot_git)?.and_then(|b| b.strip_prefix(b"gitdir: ").map(join_to(workdir)))
            else {
                continue;
            };
            target?
        };
        // It may be a link to another computer, so asking the system about it is not enough.
        match local(&git_dir.join("HEAD")) {
            Ok(head) if head.is_file() => {}
            Err(Error::Outside) => return Err(Error::Outside),
            _ => continue,
        }
        let common_dir = match read(&git_dir.join("commondir"))? {
            Some(target) => join_to(&git_dir)(&target)?,
            None => git_dir.clone(),
        };
        return Ok(Some(Repo {
            workdir: workdir.to_path_buf(),
            git_dir,
            common_dir,
        }));
    }
    Ok(None)
}

/// Where the repository of `folder` is now. `None` without Git.
///
/// shortcut: a reftable repository gives an error, because its `HEAD` file only has a name that is not
/// valid. Read its tables when the changes of these repositories show on the screen (G3).
pub(crate) fn head(folder: &Path) -> Result<Option<Head>, Error> {
    /// Git may show more, when two commits start with the same ones.
    const SHORT: usize = 7;
    let Some(repo) = find(folder)? else {
        return Ok(None);
    };
    let head = read(&repo.git_dir.join("HEAD"))?.ok_or(Error::NotFound)?;
    let head = head.trim();
    let Some(name) = head.strip_prefix(b"ref:") else {
        let is_hash = matches!(head.len(), 40 | 64) && head.iter().all(u8::is_ascii_hexdigit);
        let short = head.get(..SHORT).filter(|_| is_hash);
        let short = short.ok_or_else(|| Error::Other("HEAD is not valid".into()))?;
        return Ok(Some(Head::Detached(short.to_str_lossy().into_owned())));
    };
    // After this it has no `..`, no drive and no `\`, so it stays in the folder of the repository.
    let name = gix::validate::reference::name(name.trim().as_bstr())
        .map_err(|e| Error::Other(e.to_string()))?;
    let short = name.strip_prefix(b"refs/heads/").unwrap_or(name);
    let short = short.to_str_lossy().into_owned();
    Ok(Some(match has_commit(&repo, name)? {
        true => Head::Branch(short),
        false => Head::NoCommits(short),
    }))
}

/// Git keeps a branch in a file of its own or in a list with the others.
fn has_commit(repo: &Repo, name: &BStr) -> Result<bool, Error> {
    let file = gix::path::from_bstr(name).map_err(|_| Error::UnsupportedEncoding)?;
    match read(&repo.common_dir.join(file)) {
        // A folder with the name of the branch has other branches.
        Ok(None) | Err(Error::NotAFile) => {}
        found => return found.map(|_| true),
    }
    let packed = read(&repo.common_dir.join("packed-refs"))?.unwrap_or_default();
    Ok(packed
        .lines()
        .any(|line| line.split_once_str(" ").is_some_and(|(_, n)| n == name)))
}

/// The folder of the nearest repository, from `folder` up.
pub(crate) fn workdir(folder: &Path) -> Result<Option<PathBuf>, Error> {
    Ok(find(folder)?.map(|repo| repo.workdir))
}

/// Turns the content of a file that names a folder into the real path of that folder.
fn join_to(base: &Path) -> impl Fn(&[u8]) -> Result<PathBuf, Error> {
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
fn read(file: &Path) -> Result<Option<Vec<u8>>, Error> {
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

/// `core.excludesFile`, or `git/ignore` in the configuration folder of the person.
fn excludes_file(repo: &Repo, local_config: &File) -> Result<Option<PathBuf>, Error> {
    let env = &mut |name: &str| std::env::var_os(name);
    let home = gix::path::env::home_dir();
    let key = "core.excludesFile";
    let mut value = local_config.path(key);
    let from_project = value.is_some();
    if value.is_none() {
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
        let global =
            File::from_paths_metadata(files, options).map_err(|e| Error::Other(e.to_string()))?;
        value = global.and_then(|g| g.path(key));
    }
    let Some(value) = value else {
        return Ok(gix::path::env::xdg_config("ignore", env));
    };
    if value.is_empty() {
        return Ok(None);
    }
    let file = value
        .interpolate(gix::config::path::interpolate::Context {
            home_dir: home.as_deref(),
            ..Default::default()
        })
        .map_err(|e| Error::Other(e.to_string()))?;
    if from_project && is_remote(&file) {
        return Err(Error::Outside);
    }
    Ok(Some(repo.workdir.join(file)))
}

/// Where the installed Git keeps the system configuration, found from the place of its program. `gix` may
/// run `git` to answer this, and Readtree never does.
fn system_config() -> Option<PathBuf> {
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
fn index(repo: &Repo, local_config: &File) -> Result<Option<gix::index::File>, Error> {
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
    let sha256 = local_config
        .string("extensions.objectFormat")
        .is_some_and(|f| f.eq_ignore_ascii_case(b"sha256"));
    let hash = if sha256 {
        gix::hash::Kind::Sha256
    } else {
        gix::hash::Kind::Sha1
    };
    gix::index::File::at(file, hash, false, Default::default())
        .map(Some)
        .map_err(|e| Error::Other(e.to_string()))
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
