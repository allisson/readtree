//! A project with every kind of file that the core has to survive, and the picture of it before and after.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// Reserved for documentation (RFC 5737), so no real computer answers.
pub const OTHER_COMPUTER: &str = "192.0.2.1";

/// A folder that is deleted at the end of the test.
pub struct TempDir(pub PathBuf);
impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("readtree-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn link(target: &str, at: &Path, folder: bool) {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, at).map(|()| _ = folder);
    #[cfg(windows)]
    let made = if folder {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    };
    made.unwrap_or_else(|e| panic!("link {}: {e}", at.display()));
}

fn git(dir: &Path, args: &[&str]) {
    let mut git = Command::new("git");
    git.current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"]);
    let out = git.args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `project` is what the tests open. `outside` is next to it, and must never be read.
pub fn build(base: &Path) -> PathBuf {
    let project = base.join("project");
    fs::create_dir_all(project.join("src/deep/er")).unwrap();
    fs::create_dir_all(project.join("empty")).unwrap();
    fs::create_dir_all(base.join("outside")).unwrap();
    fs::write(base.join("outside/secret.txt"), "secret").unwrap();
    let write = |name: &str, bytes: &[u8]| fs::write(project.join(name), bytes).unwrap();
    write("README.md", b"# Hello\n");
    write("src/main.rs", b"fn main() {\n    println!(\"hi\");\n}\n");
    write("src/deep/er/last.txt", b"last\n");
    write("binary.bin", b"a\0b");
    write("latin1.txt", b"ol\xE1");
    write("utf16.txt", b"\xFF\xFEa\0b\0");
    write(".hidden", b"hidden\n");
    git(&project, &["init", "-q"]);
    git(&project, &["add", "README.md", "src"]);
    git(&project, &["commit", "-q", "-m", "first"]);
    // A change made after the commit, so that a careless status would want to refresh the index.
    write(
        "src/main.rs",
        b"fn main() {\n    println!(\"changed\");\n}\n",
    );

    let l = |target: &str, name: &str, folder| link(target, &project.join(name), folder);
    let join = |parts: &[&str]| parts.join(std::path::MAIN_SEPARATOR_STR);
    l("README.md", "link-file", false);
    l(&join(&["src", "..", "README.md"]), "link-dots", false);
    l("src", "link-folder", true);
    l(
        &join(&["link-folder", "main.rs"]),
        "link-through-folder",
        false,
    );
    l(
        project.join("README.md").to_str().unwrap(),
        "link-absolute",
        false,
    );
    l(".", "link-self", true);
    l("cycle-b", "cycle-a", false);
    l("cycle-a", "cycle-b", false);
    l("nothing", "link-broken", false);
    l(
        &join(&["..", "outside", "secret.txt"]),
        "out-relative",
        false,
    );
    l(
        base.join("outside/secret.txt").to_str().unwrap(),
        "out-absolute",
        false,
    );
    l(&join(&["..", "outside"]), "out-folder", true);
    // As a file and as a folder: on Windows, only looking one of these up connects to the computer.
    l(
        &format!(r"\\{OTHER_COMPUTER}\share\file"),
        "out-computer-file",
        false,
    );
    l(
        &format!(r"\\{OTHER_COMPUTER}\share"),
        "out-computer-folder",
        true,
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert!(
            Command::new("mkfifo")
                .arg(project.join("pipe"))
                .status()
                .unwrap()
                .success()
        );
        write("denied.txt", b"denied\n");
        fs::set_permissions(
            project.join("denied.txt"),
            fs::Permissions::from_mode(0o000),
        )
        .unwrap();
    }
    project
}

type Item = (Option<SystemTime>, Option<u64>, Vec<u8>);

/// Every path below `dir`, including `.git`, with its modification date, size and content.
pub fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Item> {
    let mut all = BTreeMap::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(path) = todo.pop() {
        let meta = fs::symlink_metadata(&path).unwrap();
        let mut content = vec![];
        if meta.is_dir() {
            todo.extend(fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        } else if meta.is_symlink() {
            content = fs::read_link(&path)
                .unwrap()
                .into_os_string()
                .into_encoded_bytes();
        } else if meta.is_file() {
            // The file without permission: only its date and size can be compared.
            content = fs::read(&path).unwrap_or_default();
        }
        all.insert(path, (meta.modified().ok(), Some(meta.len()), content));
    }
    all
}
