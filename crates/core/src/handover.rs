//! What the person opens from the terminal, also when the app is already open (docs/spec.md, P7).
//!
//! The app that is open holds a lock on a file. Another one that starts finds it, leaves the paths in a
//! file next to it, and ends when the first one takes them.

use crate::settings::{app_file, create_app_file, read_text, remove_app_file, write_text};
use crate::{Core, Error, Line, ProjectId, RelPath, Watch, git, split_line};
use std::fs::{self, TryLockError};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, process};

const LOCK: &str = "open.lock";
/// The names of the requests start with this, and end with `.txt`.
const REQUEST: &str = "open-";
/// An app that does not answer for this long is stuck.
const LIMIT: Duration = Duration::from_secs(10);

/// A folder, or a file with its project and maybe a line.
pub type Given = Result<(ProjectId, Option<(RelPath, Option<Line>)>), Error>;

impl Core {
    /// Gives the command line of this process to the app that is already open, and says if it took it.
    /// Without another app, this one takes the place, until it ends.
    pub fn hand_over(&self) -> bool {
        // Without the lock, each app has its own window, and the last one to write keeps the session.
        let Some(lock) = create_app_file(LOCK) else {
            return false;
        };
        let taken = || matches!(lock.try_lock(), Err(TryLockError::WouldBlock));
        if taken() {
            let name = format!("{REQUEST}{}.txt", process::id());
            // shortcut: a path that is not valid text does not open in a window that is already open.
            // Keep its bytes if someone has a path like that.
            let paths = env::args_os().skip(1).map(|path| {
                let path = std::path::absolute(&path).unwrap_or(path.into());
                path.to_string_lossy().into_owned()
            });
            let text = paths.collect::<Vec<_>>().join("\0");
            let Some(file) = app_file(&name).filter(|f| write_text(f, &text).is_ok()) else {
                return false;
            };
            let start = Instant::now();
            // The other one may be closing, and then this one takes its place.
            while taken() {
                if !file.exists() {
                    return true;
                }
                if start.elapsed() > LIMIT {
                    remove_app_file(&name);
                    return false;
                }
                sleep(Duration::from_millis(20));
            }
            remove_app_file(&name);
        }
        *self.lock.lock().unwrap() = Some(lock);
        false
    }

    /// Opens what the command line of this process gives.
    pub fn open_from_command_line(&self) -> Vec<Given> {
        let paths = env::args_os().skip(1);
        paths.map(|p| self.open_given(Path::new(&p))).collect()
    }

    /// Says when to look at [`Core::requests`]. `None` if this app did not get the lock.
    pub fn watch_requests(&self) -> Option<Watch> {
        self.lock.lock().unwrap().as_ref()?;
        Some(Watch::new(app_file(LOCK)?.canonicalize().ok()?.parent()?))
    }

    /// Takes what other apps left, and opens it. `None` without any. A request with no path only asks for
    /// the window.
    pub fn requests(&self) -> Option<Vec<Given>> {
        let folder = app_file(LOCK)?;
        let mut names: Vec<_> = fs::read_dir(folder.parent()?)
            .ok()?
            .filter_map(|item| item.ok()?.file_name().into_string().ok())
            .filter(|name| name.starts_with(REQUEST) && name.ends_with(".txt"))
            .collect();
        names.sort();
        let texts: Vec<_> = names
            .iter()
            .filter_map(|name| {
                let text = read_text(&app_file(name)?)?;
                // The other app waits for this. A request that stays would open again and again.
                remove_app_file(name).then_some(text)
            })
            .collect();
        let paths = texts.iter().flat_map(|t| t.split('\0'));
        let paths = paths.filter(|p| !p.is_empty());
        let given = paths.map(|p| self.open_given(Path::new(p))).collect();
        (!texts.is_empty()).then_some(given)
    }

    /// The project of a file is its Git repository or, without one, its folder.
    fn open_given(&self, path: &Path) -> Given {
        // A path that exists is only a path, even if it ends like a line.
        let with_line = || {
            let (file, line) = split_line(path.to_str()?)?;
            Some((Path::new(file), Some(line))).filter(|(file, _)| file.is_file())
        };
        let (path, line) = match path.exists() {
            true => (path, None),
            false => with_line().unwrap_or((path, None)),
        };
        let real = path.canonicalize()?;
        if real.is_dir() {
            return Ok((self.open(path)?, None));
        }
        let folder = real.parent().filter(|_| real.is_file());
        let folder = folder.ok_or(Error::NotAFile)?;
        // Data of Git that cannot be read is not a reason to refuse the file.
        let root = git::workdir(folder).ok().flatten();
        let root = root.unwrap_or_else(|| folder.into());
        let file = RelPath::root().child(real.strip_prefix(&root).unwrap().as_os_str());
        // The name that the person used, if it leads to the same folder.
        let path = std::path::absolute(path)?;
        let named = path
            .ancestors()
            .skip(1)
            .find(|p| p.canonicalize().is_ok_and(|p| p == root));
        let named = named.unwrap_or(&root).to_path_buf();
        Ok((self.add(root, named), Some((file, line))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_opens_the_repository_that_has_it() {
        let dir = env::temp_dir().join(format!("readtree-given-{}", process::id()));
        let _ = fs::remove_dir_all(&dir);
        for folder in ["repo/.git", "repo/src/deep", "plain/sub", "broken/.git"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::write(dir.join("repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
        for file in ["repo/src/deep/a.rs", "plain/sub/b.txt", "broken/c.txt"] {
            fs::write(dir.join(file), "").unwrap();
        }
        let core = Core::default();
        let open = |path: &str| {
            let (id, file) = core.open_given(&dir.join(path)).unwrap();
            assert_eq!(core.folder(id), dir.join(core.name(id)).to_string_lossy());
            (id, core.name(id), file.map(|(f, _)| f.to_string()))
        };
        let (repo, name, file) = open("repo/src/deep/a.rs");
        assert_eq!(
            (name.as_str(), file.as_deref()),
            ("repo", Some("src/deep/a.rs"))
        );
        assert_eq!(open("repo"), (repo, "repo".into(), None));
        // A `.git` that is not a repository does not count.
        assert_eq!(open("broken/c.txt").2.as_deref(), Some("c.txt"));
        let (id, file) = core.open_given(&dir.join("plain/sub/b.txt")).unwrap();
        assert_eq!(core.name(id), "sub");
        assert_eq!(file.unwrap().0.to_string(), "b.txt");
        let line = |path: &str| core.open_given(&dir.join(path)).unwrap().1.unwrap().1;
        assert_eq!(line("plain/sub/b.txt"), None);
        let at = Line { line: 6, column: 1 };
        assert_eq!(line("plain/sub/b.txt:7:2"), Some(at));
        for path in ["plain/sub:7", "none:7"] {
            assert_eq!(core.open_given(&dir.join(path)), Err(Error::NotFound));
        }
        assert_eq!(core.open_given(&dir.join("none")), Err(Error::NotFound));

        #[cfg(unix)]
        {
            // Windows does not accept this name.
            fs::write(dir.join("plain/sub/b.txt:7"), "").unwrap();
            assert_eq!(line("plain/sub/b.txt:7"), None);
            // A link opens what it leads to, in the project that has it.
            let link = dir.join("plain/link.rs");
            std::os::unix::fs::symlink(dir.join("repo/src/deep/a.rs"), &link).unwrap();
            let (id, file) = core.open_given(&link).unwrap();
            assert_eq!(
                (id, file.unwrap().0.to_string()),
                (repo, "src/deep/a.rs".into())
            );
            let pipe = Path::new("/dev/null");
            assert_eq!(core.open_given(pipe), Err(Error::NotAFile));
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
