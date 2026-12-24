//! What Git ignores (docs/spec.md, sections 4.2 and 5).
//!
//! It reads only the files it needs, instead of opening the repository with `gix`: a `.git` that came with
//! the project can name another computer in many places, and each path is checked here before it is used.

use crate::path::{is_remote, local};
use crate::{Entry, Error, Kind, MAX_FILE_BYTES};
use gix::bstr::{BStr, BString, ByteSlice};
use gix::config::{File, Source, file::Metadata, file::includes, file::init};
use gix::glob::pattern::Case;
use gix::ignore::{Search, search::Ignore};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

struct Repo {
    /// The folder with the `.git` entry.
    workdir: PathBuf,
    git_dir: PathBuf,
    /// Different from `git_dir` in a worktree: the configuration and `info/exclude` are here.
    common_dir: PathBuf,
}

/// Marks the entries of `folder` that Git ignores. After an error or without Git, none is marked.
///
/// The repository is the nearest one, so a repository inside another follows its own rules.
pub(crate) fn mark_ignored(folder: &Path, entries: &mut [Entry]) -> Result<(), Error> {
    let Some(repo) = find(folder)? else {
        return Ok(());
    };
    let config = repo.common_dir.join("config");
    let local_config = read(&config)?.unwrap_or_default();
    // shortcut: files that the repository configuration includes are not read. Check each of their paths
    // here if someone sets `core.excludesFile` that way.
    let meta = Metadata::from(Source::Local);
    let local_config = File::from_bytes_no_includes(&local_config, meta, Default::default())
        .map_err(|e| Error::Other(e.to_string()))?;
    let case = match local_config.boolean("core.ignoreCase") {
        Ok(Some(true)) => Case::Fold,
        _ => Case::Sensitive,
    };

    let mut rules = Search::default();
    let mut add = |file: &Path, base: Option<&Path>| -> Result<(), Error> {
        let bytes = read(file)?.unwrap_or_default();
        Ok(rules.add_patterns_buffer(&bytes, file, base, Ignore::default())?)
    };
    // The last rule that matches wins, so the order goes from the weakest file to the strongest.
    if let Some(file) = excludes_file(&repo, &local_config)? {
        add(&file, None)?;
    }
    add(&repo.common_dir.join("info/exclude"), None)?;

    let inside = folder.strip_prefix(&repo.workdir).unwrap_or(Path::new(""));
    let mut dir = repo.workdir.clone();
    let mut prefix = BString::default();
    let mut all = false;
    for part in std::iter::once(None).chain(inside.iter().map(Some)) {
        if let Some(name) = part {
            dir.push(name);
            prefix.extend_from_slice(&bytes_of(name.as_ref())?);
            if is_match(&rules, prefix.as_bstr(), true, case) {
                // Git does not look inside an ignored folder, so no rule there can bring a file back.
                all = true;
                break;
            }
            prefix.push(b'/');
        }
        let file = dir.join(".gitignore");
        // Like Git, it does not follow a link here.
        if fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            let bytes = read(&file)?.unwrap_or_default();
            rules.add_patterns_buffer(&bytes, &file, Some(&repo.workdir), Ignore::default())?;
        }
    }

    let mut prefix = bytes_of(inside)?;
    if !prefix.is_empty() {
        prefix.push(b'/');
    }
    let mut ignored = vec![];
    for (ix, entry) in entries.iter().enumerate() {
        let mut path = prefix.clone();
        path.extend_from_slice(&bytes_of(entry.path.file_name().as_ref())?);
        if all || is_match(&rules, path.as_bstr(), entry.kind == Kind::Folder, case) {
            ignored.push((ix, path));
        }
    }
    if ignored.is_empty() {
        return Ok(());
    }
    // shortcut: names are compared byte by byte. A tracked file whose name on disk differs in case or in
    // Unicode form from the index would show as ignored, if a rule also matches it.
    let index = index(&repo, &local_config)?;
    for (ix, path) in ignored {
        let path = path.as_bstr();
        entries[ix].ignored = !index
            .as_ref()
            .is_some_and(|i| i.entry_range(path).is_some() || i.path_is_directory(path));
    }
    Ok(())
}

fn is_match(rules: &Search, path: &BStr, folder: bool, case: Case) -> bool {
    rules
        .pattern_matching_relative_path(path, Some(folder), case)
        .is_some_and(|m| !m.pattern.is_negative())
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
        if !git_dir.join("HEAD").is_file() {
            continue;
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
        .take(MAX_FILE_BYTES)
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
}
