//! The real disk and the real watch of the system.

mod common;

use common::{TempDir, build, git, snapshot};
use readtree_core::{Changes, Core, ProjectId, RelPath, Watch};
use std::fs;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake};
use std::thread::{self, Thread, sleep};
use std::time::{Duration, Instant};

struct Unpark(Thread);
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Waits for a change the way the interface does. False if none came.
fn wait(watch: &Watch, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    let waker = Arc::new(Unpark(thread::current())).into();
    let mut changed = pin!(watch.changed());
    while changed.as_mut().poll(&mut Context::from_waker(&waker)) == Poll::Pending {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        thread::park_timeout(left);
    }
    true
}

/// Waits until a change makes `check` true.
fn until(watch: &Watch, what: &str, check: impl Fn(&Changes) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if wait(watch, Duration::from_secs(1)) && check(&watch.take()) {
            return;
        }
    }
    panic!("no change: {what}");
}

/// The fixture was just written, and the system may still report that.
fn settle(watch: &Watch) {
    while wait(watch, Duration::from_millis(500)) {
        watch.take();
    }
}

fn path(text: &str) -> RelPath {
    RelPath::parse(text).unwrap()
}

#[test]
fn reports_what_other_programs_change() {
    let dir = TempDir::new("watch");
    let project = build(&dir.0);
    let core = Core::default();
    let id = core.open_picked(&project).unwrap();
    let watch = core.watch(id);
    settle(&watch);

    let folder = |name: &'static str| move |c: &Changes| c.in_folder(&path(name));
    fs::write(project.join("src/new.rs"), "new\n").unwrap();
    until(&watch, "a new file", folder("src"));
    fs::create_dir_all(project.join("added/deep")).unwrap();
    until(&watch, "a new folder", folder(""));
    settle(&watch);
    fs::write(project.join("added/deep/file"), "x").unwrap();
    until(&watch, "a file in a new folder", folder("added/deep"));
    fs::rename(project.join("added"), project.join("moved")).unwrap();
    until(&watch, "a moved folder", folder("moved/deep"));
    fs::remove_file(project.join("src/new.rs")).unwrap();
    until(&watch, "a deleted file", folder("src"));

    fs::write(project.join("README.md"), "# Changed\n").unwrap();
    // Through a link too, even though the change has the name of the target.
    let again = |name: &'static str| {
        let core = &core;
        move |c: &Changes| {
            core.read_changed(id, c, &path("src/main.rs"), false)
                .is_none()
                && core.read_changed(id, c, &path(name), false) == Some(Ok("# Changed\n".into()))
        }
    };
    until(&watch, "a changed file", |c| {
        again("README.md")(c) && again("link-file")(c)
    });
}

#[test]
fn reading_and_what_is_outside_are_not_changes() {
    let dir = TempDir::new("watch-quiet");
    let core = Core::default();
    let id = core.open_picked(&build(&dir.0)).unwrap();
    let watch = core.watch(id);
    settle(&watch);
    // Windows may save the date of a new folder only when someone opens it, and reports that once. If each
    // read were a change, the app would read again forever.
    read_everything(&core, id, &RelPath::root());
    // This also opens the folders that the app does not, such as the ones in `.git`.
    snapshot(&dir.0);
    settle(&watch);
    let before = snapshot(&dir.0);
    read_everything(&core, id, &RelPath::root());
    assert_eq!(before, snapshot(&dir.0));
    fs::write(dir.0.join("outside/new.txt"), "x").unwrap();
    sleep(Duration::from_millis(300));
    assert_eq!(watch.take(), Changes::default());
}

/// The `.git` of a worktree and the one of a subfolder are outside the project.
#[test]
fn reports_what_git_changes_outside_the_project() {
    for format in ["files", "reftable"] {
        check_git_outside(format);
    }
}

fn check_git_outside(format: &str) {
    let dir = TempDir::new(&format!("watch-git-{format}"));
    let (repo, tree) = (dir.0.join("repo"), dir.0.join("tree"));
    fs::create_dir_all(repo.join("sub")).unwrap();
    let format = format!("--ref-format={format}");
    git(&repo, &["init", "-q", "-b", "main", &format]);
    fs::write(repo.join("sub/a.txt"), "a\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let name = tree.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "other", name]);
    git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let core = Core::default();
    for project in [&tree, &repo.join("sub")] {
        fs::write(project.join("new.txt"), "n\n").unwrap();
        let watch = core.watch(core.open_picked(project).unwrap());
        settle(&watch);
        assert!(!watch.is_partial());
        let all = |c: &Changes| *c == Changes::everything();
        git(project, &["add", "new.txt"]);
        until(&watch, "the index", all);
        settle(&watch);
        git(project, &["commit", "-q", "--allow-empty", "-m", "next"]);
        until(&watch, "a commit", all);
        settle(&watch);
        // As after a fetch.
        git(project, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        until(&watch, "a branch of another computer", all);
        settle(&watch);
        fs::write(repo.join(".git/info/exclude"), "*.log\n").unwrap();
        until(&watch, "what Git ignores", all);
        settle(&watch);
        // Git writes these without changing the list.
        git(project, &["hash-object", "-w", "new.txt"]);
        // The tables have all the references together.
        if !format.contains("reftable") {
            git(project, &["update-ref", "refs/tags/v1", "HEAD"]);
        }
        fs::write(repo.join(".git/index.lock"), "").unwrap();
        fs::remove_file(repo.join(".git/index.lock")).unwrap();
        sleep(Duration::from_millis(300));
        assert_eq!(watch.take(), Changes::default());
        git(project, &["switch", "-q", "--detach"]);
        until(&watch, "the branch", all);
    }
}

/// A `.git` that comes with a project could make the app watch the whole disk.
#[test]
#[cfg(unix)]
fn a_link_in_git_is_not_watched() {
    let dir = TempDir::new("watch-link");
    let (repo, far) = (dir.0.join("repo"), dir.0.join("far"));
    fs::create_dir_all(repo.join("sub")).unwrap();
    fs::create_dir(&far).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    fs::remove_dir(repo.join(".git/refs/heads")).unwrap();
    std::os::unix::fs::symlink(&far, repo.join(".git/refs/heads")).unwrap();
    let core = Core::default();
    let watch = core.watch(core.open_picked(&repo.join("sub")).unwrap());
    settle(&watch);
    fs::write(far.join("file"), "x").unwrap();
    sleep(Duration::from_millis(300));
    assert_eq!(watch.take(), Changes::default());
}

/// Linux watches each folder by itself, so one may fail while the others work.
#[test]
#[cfg(unix)]
fn a_folder_without_permission_does_not_stop_the_others() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("watch-denied");
    let (locked, open) = (dir.0.join("a-locked"), dir.0.join("b-open"));
    fs::create_dir(&locked).unwrap();
    fs::create_dir(&open).unwrap();
    let allow = |mode| fs::set_permissions(&locked, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o000);
    let core = Core::default();
    let id = core.open_picked(&dir.0).unwrap();
    let watch = core.watch(id);
    settle(&watch);
    fs::write(open.join("file"), "x").unwrap();
    until(&watch, "a new file", |c| {
        c.in_folder(&path("b-open")) && !c.in_folder(&path("a-locked"))
    });
    assert_eq!(watch.is_partial(), cfg!(target_os = "linux"));
    allow(0o700);
}

fn read_everything(core: &Core, id: ProjectId, folder: &RelPath) {
    for entry in core.list(id, folder).into_iter().flatten() {
        let _ = core.read(id, &entry.path, false);
        read_everything(core, id, &entry.path);
    }
}
