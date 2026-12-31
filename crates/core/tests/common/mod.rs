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

pub fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let mut git = Command::new("git");
    git.current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        // After a commit, it goes on in the background and changes `.git` during the test.
        .args(["-c", "maintenance.auto=false"]);
    let out = git.args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// Markdown that would end or freeze the app if it showed formatted.
pub fn hostile_documents() -> [(&'static str, String); 9] {
    let deep = |start: &str| start.repeat(400) + "x\n";
    let steps = |step: &str| (0..60).map(|n| "  ".repeat(n) + step).collect::<String>();
    [
        ("quotes.md", deep("> ")),
        ("lists.md", deep("- ")),
        ("more-lists.md", steps("- a\n")),
        // The parser puts each one inside the one before.
        ("open-code.md", deep("- ```\n")),
        ("tags.md", deep("<div>")),
        ("tables.md", deep("<table><tr><td>")),
        // A closing tag that a browser does not see.
        ("hidden-tags.md", deep("<div><a title='</a></div>'>")),
        ("bold.md", "*a **b ".repeat(200) + &"c** d* ".repeat(200)),
        ("long-line.md", "word ".repeat(50_000)),
    ]
}

/// Images that say their size and have nothing else. The first one is only found to be damaged when it is
/// drawn. The second one would take 16 GB.
fn hostile_images() -> [(&'static str, Vec<u8>); 2] {
    let png = |side: u32| {
        let side = side.to_be_bytes();
        [
            b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR",
            &side[..],
            &side,
            b"\x08\x06\0\0\0",
        ]
        .concat()
    };
    [("damaged.png", png(9)), ("large.png", png(65_535))]
}

/// `project` is what the tests open. `outside` is next to it, and must never be read.
pub fn build(base: &Path) -> PathBuf {
    let project = base.join("project");
    fs::create_dir_all(project.join("src/deep/er")).unwrap();
    fs::create_dir_all(project.join("empty")).unwrap();
    fs::create_dir_all(base.join("outside")).unwrap();
    fs::write(base.join("outside/secret.txt"), "secret").unwrap();
    let write = |name: &str, bytes: &[u8]| fs::write(project.join(name), bytes).unwrap();
    let computer = format!("//{OTHER_COMPUTER}/share/a.png");
    let addresses = [
        "https://example.com/a.png",
        "//example.com/b.png",
        &computer,
        "%2F%2F192.0.2.1%2Fshare%2Fa.png",
        "file:///etc/passwd",
        "../outside/drawing.svg",
        "out-svg",
        "out-computer-file",
        "pipe",
        "denied.txt",
        "src",
        "missing.png",
        "traps.svg",
        "untrusted/damaged.png",
        "untrusted/large.png",
    ];
    let images: String = addresses.map(|a| format!("![{a}]({a})\n")).concat();
    let html = "<script src='https://example.com/a.js'>fetch('https://example.com')</script>\n\n\
                <iframe src='https://example.com'></iframe><object data='../outside/drawing.svg'></object>\n\n\
                <link rel='stylesheet' href='https://example.com/a.css'><style>@import '//example.com';</style>\n\n\
                <base href='https://example.com/'><img src='x.png' onerror='alert(1)' width='1e9' height='-5'>\n\n\
                <meta http-equiv='refresh' content='0;url=https://example.com'><svg onload='alert(1)'></svg>\n";
    write(
        "README.md",
        format!("# Hello\n\n{images}\n{html}").as_bytes(),
    );
    // It is inside the project, and names files that are not.
    let secret = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'>\
                  <path fill='#123456' d='M0 0h9v9z'/></svg>";
    fs::write(base.join("outside/drawing.svg"), secret).unwrap();
    let secret = base.join("outside/drawing.svg");
    let names = [
        secret.to_str().unwrap(),
        "../outside/drawing.svg",
        &computer,
    ];
    let names = names.map(|a| format!("<image width='9' height='9' href='{a}'/>"));
    let traps = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'>\
                 <path fill='#abcdef' d='M0 0h5v5z'/>";
    write(
        "traps.svg",
        format!("{traps}{}</svg>", names.concat()).as_bytes(),
    );
    fs::create_dir(project.join("untrusted")).unwrap();
    for (name, text) in hostile_documents() {
        write(&format!("untrusted/{name}"), text.as_bytes());
    }
    for (name, bytes) in hostile_images() {
        write(&format!("untrusted/{name}"), &bytes);
    }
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
    l(&join(&["..", "outside", "drawing.svg"]), "out-svg", false);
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
    // Repositories that send whoever reads their Git data to the other computer.
    let share = format!(r"\\{OTHER_COMPUTER}\share");
    for (name, file, text) in [
        ("git-file", ".git", format!("gitdir: {share}")),
        ("git-common", ".git/commondir", share.clone()),
        (
            "git-borrowed",
            ".git/objects/info/alternates",
            share.clone(),
        ),
        (
            "git-config",
            ".git/config",
            format!("[core]\nexcludesFile = {}/x", share.replace('\\', "/")),
        ),
        (
            "git-include",
            ".git/config",
            format!("[include]\npath = {}/x", share.replace('\\', "/")),
        ),
    ] {
        let file = project.join("src/traps").join(name).join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        if !file.ends_with(".git") {
            let head = project.join("src/traps").join(name).join(".git/HEAD");
            fs::write(head, "ref: refs/heads/main\n").unwrap();
        }
        fs::write(file, text).unwrap();
    }
    for (name, target, folder) in [
        ("rules-link", ".gitignore", false),
        ("git-link", ".git", true),
        ("git-head", ".git/HEAD", false),
        ("git-objects", ".git/objects", true),
        ("git-pack", ".git/objects/pack", true),
        ("git-object", ".git/objects/00", true),
        ("git-refs", ".git/refs/heads", true),
        ("git-branch", ".git/refs/heads/branch", true),
    ] {
        let dir = project.join("src/traps").join(name);
        fs::create_dir_all(dir.join(target).parent().unwrap()).unwrap();
        if target.starts_with(".git/objects") || target.starts_with(".git/refs") {
            fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }
        link(&share, &dir.join(target), folder);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Opening one of these would wait forever.
        let git_dir = project.join("src/traps/git-pipe/.git");
        fs::create_dir_all(&git_dir).unwrap();
        fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let rules = project.join("src/traps/rules-pipe");
        fs::create_dir_all(&rules).unwrap();
        for pipe in [git_dir.join("config"), rules.join(".gitignore")] {
            assert!(Command::new("mkfifo").arg(pipe).status().unwrap().success());
        }
        assert!(
            Command::new("mkfifo")
                .arg(project.join("pipe"))
                .status()
                .unwrap()
                .success()
        );
        // Pasting this name in a terminal would run its second line. Windows does not accept it.
        write("untrusted/a\ntouch pasted", b"a name with two lines\n");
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
