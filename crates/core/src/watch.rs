//! Says what changed on the disk (docs/spec.md, C9). It reports paths and reads no content.

use crate::git;
use crate::path::{RelPath, local};
use notify::{Config, ErrorKind, Event, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::future::poll_fn;
use std::mem::take;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Poll, Waker};

/// What changed since the last time someone asked. The paths start at the project folder.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Folders with a name that appeared, changed or went away.
    parents: HashSet<PathBuf>,
    /// These changed, and so may have everything below them.
    paths: HashSet<PathBuf>,
}

impl Changes {
    pub fn everything() -> Self {
        Self {
            parents: HashSet::new(),
            paths: HashSet::from([PathBuf::new()]),
        }
    }

    /// The list of files in `folder` may be different.
    pub fn in_folder(&self, folder: &RelPath) -> bool {
        self.parents.contains(folder.as_path()) || self.at(folder.as_path())
    }

    /// The content of `file` may be different, but not because of the target of a link.
    pub fn reach(&self, file: &RelPath) -> bool {
        self.at(file.as_path())
    }

    /// The content of `path` may be different.
    pub(crate) fn at(&self, path: &Path) -> bool {
        path.ancestors().any(|p| self.paths.contains(p))
    }

    fn is_empty(&self) -> bool {
        self.parents.is_empty() && self.paths.is_empty()
    }

    fn add(&mut self, path: &Path) {
        let git = path.iter().position(|name| name == ".git");
        if let Some(depth) = git {
            if matters(&path.iter().skip(depth + 1).collect::<PathBuf>()) {
                self.paths.insert(path.iter().take(depth).collect());
            }
            return;
        }
        let parent = path.parent().unwrap_or(Path::new(""));
        if path.file_name() == Some(OsStr::new(".gitignore")) {
            self.paths.insert(parent.to_path_buf());
        }
        self.parents.insert(parent.to_path_buf());
        self.paths.insert(path.to_path_buf());
    }
}

/// Git writes in its folder all the time. Only some files there change what it ignores or lists as changed.
fn matters(inside: &Path) -> bool {
    let files = [
        "",
        "HEAD",
        "index",
        "config",
        "config.worktree",
        "packed-refs",
        // It changes with any reference.
        "reftable/tables.list",
        "info/exclude",
        "info/attributes",
    ];
    // A commit may change only the file of its branch.
    let folders = ["refs/heads", "refs/remotes", "refs/tags"];
    let is_branch = folders.iter().any(|folder| inside.starts_with(folder))
        && inside.extension().is_none_or(|e| e != "lock");
    is_branch || files.iter().any(|f| inside == Path::new(f))
}

/// The folders of Git outside the project, when it is a worktree or is inside a repository.
fn git_outside(root: &Path) -> Vec<PathBuf> {
    // What is wrong with the repository shows in Changes.
    let Ok(Some(repo)) = git::find(root) else {
        return vec![];
    };
    // They have no links by now, and this is the name that the system reports.
    let real = [repo.git_dir, repo.common_dir].map(|dir| dir.canonicalize());
    let mut dirs: Vec<_> = real.into_iter().flatten().collect();
    dirs.dedup();
    dirs.retain(|dir| !dir.starts_with(root));
    dirs
}

/// Only where the files that matter are: on Linux, each folder of `objects` would take one more watch.
fn places(git_dir: &Path) -> impl Iterator<Item = (PathBuf, RecursiveMode)> {
    let inside = [
        ("info", RecursiveMode::NonRecursive),
        ("refs/heads", RecursiveMode::Recursive),
        ("refs/remotes", RecursiveMode::Recursive),
        ("refs/tags", RecursiveMode::Recursive),
        ("reftable", RecursiveMode::NonRecursive),
    ];
    let inside = inside.map(|(name, mode)| (git_dir.join(name), mode));
    // A link may lead to the whole disk.
    let is_real = |dir: &Path| local(dir).is_ok_and(|real| real == dir && real.is_dir());
    let inside = inside.into_iter().filter(move |(dir, _)| is_real(dir));
    std::iter::once((git_dir.to_path_buf(), RecursiveMode::NonRecursive)).chain(inside)
}

#[derive(Default)]
struct State {
    changes: Changes,
    partial: bool,
    waker: Option<Waker>,
}

/// Watches a project until it is dropped, and also its `.git` when that is outside the project folder.
///
/// shortcut: other files outside the project, such as the `.gitignore` above a subfolder, are not watched, nor
/// is a repository created above it later. Both count when the window becomes active. Watch them if that is
/// not enough.
pub struct Watch {
    state: Arc<Mutex<State>>,
    _watcher: Option<RecommendedWatcher>,
}

impl Watch {
    /// It takes time in a large project on Linux, which watches each folder.
    pub(crate) fn new(root: &Path) -> Self {
        // What changed before the watch started is unknown.
        let state = Arc::new(Mutex::new(State {
            changes: Changes::everything(),
            ..State::default()
        }));
        let config = Config::default()
            // Without this, Linux also reports what the app itself reads.
            .with_event_kinds(EventKindMask::CORE)
            // A link may point outside the project, or to another computer.
            .with_follow_symlinks(false);
        let git = git_outside(root);
        let mut all = vec![(root.to_path_buf(), RecursiveMode::Recursive)];
        all.extend(git.iter().flat_map(|dir| places(dir)));
        let (seen, base) = (state.clone(), root.to_path_buf());
        let handler = move |event| add_event(&mut lock(&seen), &base, &git, event);
        let mut watcher = RecommendedWatcher::new(handler, config).ok();
        let watch = |w: &mut RecommendedWatcher| -> Vec<_> {
            let refused = all
                .iter()
                .filter_map(|(dir, mode)| w.watch(dir, *mode).err());
            refused.collect()
        };
        let refused = watcher.as_mut().map(watch);
        if refused.as_ref().is_none_or(|errors| !errors.is_empty()) {
            lock(&state).partial = true;
        }
        // At the limit of the system, keeping the watches would leave none for other programs. After any
        // other error, such as a folder without permission, the rest is still watched.
        let mut refused = refused.iter().flatten();
        if refused.any(|e| matches!(e.kind, ErrorKind::MaxFilesWatch)) {
            watcher = None;
        }
        Self {
            state,
            _watcher: watcher,
        }
    }

    /// Waits until something changes.
    pub async fn changed(&self) {
        poll_fn(|cx| {
            let mut state = lock(&self.state);
            if !state.changes.is_empty() {
                return Poll::Ready(());
            }
            state.waker = Some(cx.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// The changes since the last call.
    pub fn take(&self) -> Changes {
        take(&mut lock(&self.state).changes)
    }

    /// The system refused to watch everything, so some changes are not reported.
    pub fn is_partial(&self) -> bool {
        lock(&self.state).partial
    }

    /// Reports everything as changed.
    pub fn refresh(&self) {
        let mut state = lock(&self.state);
        state.changes = Changes::everything();
        wake(&mut state);
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap()
}

fn wake(state: &mut State) {
    if let Some(waker) = state.waker.take() {
        waker.wake();
    }
}

/// `git` has the folders of Git outside `root`.
fn add_event(state: &mut State, root: &Path, git: &[PathBuf], event: notify::Result<Event>) {
    match event {
        Ok(event) if !event.need_rescan() => {
            for path in &event.paths {
                if let Ok(path) = path.strip_prefix(root) {
                    state.changes.add(path);
                    continue;
                }
                // The one of a worktree is inside the one of its repository.
                let inside = git.iter().filter_map(|dir| path.strip_prefix(dir).ok());
                let inside: Vec<_> = inside.collect();
                if inside.is_empty() || inside.into_iter().any(matters) {
                    state.changes = Changes::everything();
                }
            }
        }
        // Some events were lost.
        Ok(_) => state.changes = Changes::everything(),
        Err(_) => {
            state.partial = true;
            state.changes = Changes::everything();
        }
    }
    if !state.changes.is_empty() {
        wake(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{EventKind, Flag, ModifyKind};

    fn after(paths: &[&str]) -> Changes {
        let mut changes = Changes::default();
        paths.iter().for_each(|p| changes.add(Path::new(p)));
        changes
    }

    fn folder(changes: &Changes, path: &str) -> bool {
        changes.in_folder(&RelPath::parse(path).unwrap())
    }

    #[test]
    fn a_change_reaches_its_folder_and_what_is_below_it() {
        let changes = after(&["a/b"]);
        assert!(folder(&changes, "a") && folder(&changes, "a/b") && folder(&changes, "a/b/c"));
        assert!(!folder(&changes, "") && !folder(&changes, "x") && !folder(&changes, "a/bc"));
        assert!(changes.at(Path::new("a/b")) && !changes.at(Path::new("a/c")));
    }

    #[test]
    fn only_some_files_of_git_matter_in_its_folder() {
        for noise in [
            ".git/index.lock",
            ".git/objects/ab/cd",
            "sub/.git/logs/HEAD",
            ".git/refs/heads/main.lock",
            ".git/refs/tags/v1.lock",
        ] {
            assert!(after(&[noise]).is_empty(), "{noise}");
        }
        for rules in [
            "sub/.git",
            "sub/.git/index",
            "sub/.git/info/exclude",
            "sub/.git/refs/heads/a/b",
            "sub/.git/refs/remotes/origin/main",
            "sub/.git/refs/tags/v1",
            "sub/.git/packed-refs",
            "sub/.gitignore",
        ] {
            let changes = after(&[rules]);
            assert!(folder(&changes, "sub/deep/er"), "{rules}");
            assert!(!folder(&changes, "other"), "{rules}");
        }
    }

    #[test]
    fn lost_events_and_errors_mean_everything() {
        let root = Path::new("/root");
        let lost = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        let elsewhere = Event::new(EventKind::Modify(ModifyKind::Any)).add_path("/other".into());
        let refused = notify::Error::new(ErrorKind::MaxFilesWatch);
        for (event, partial) in [
            (Ok(lost), false),
            (Ok(elsewhere), false),
            (Err(refused), true),
        ] {
            let mut state = State::default();
            add_event(&mut state, root, &[], event);
            assert_eq!(state.changes, Changes::everything());
            assert_eq!(state.partial, partial);
        }
    }

    #[test]
    fn a_folder_that_cannot_be_watched_is_partial() {
        let watch = Watch::new(Path::new("/readtree/does/not/exist"));
        assert!(watch.is_partial());
        assert_eq!(watch.take(), Changes::everything());
        watch.refresh();
        assert_eq!(watch.take(), Changes::everything());
    }
}
