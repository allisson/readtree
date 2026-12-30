//! Compares what the core marks as ignored with what `git check-ignore` says.
//! One test in its own process, because it changes the environment.

#[allow(dead_code)]
#[path = "common/blame.rs"]
mod blame;
#[allow(dead_code)]
mod common;

use common::{TempDir, git, link, snapshot};
use readtree_core::{Core, Kind, RelPath};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Weak};

fn write(dir: &Path, name: &str, text: &str) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Every file, and the ones marked as ignored. The folders marked go in the third list.
/// It also checks that go to file finds the others, except the links.
fn marked(folder: &Path) -> [BTreeSet<String>; 3] {
    let core = Core::default();
    let id = core.open_picked(folder).unwrap();
    let [mut files, mut ignored, mut folders] = [const { BTreeSet::new() }; 3];
    let mut to_find = BTreeSet::new();
    let mut todo = vec![RelPath::root()];
    while let Some(at) = todo.pop() {
        for entry in core.list(id, &at).unwrap() {
            let path = entry.path.to_string();
            if entry.kind == Kind::Folder {
                todo.push(entry.path);
                if entry.ignored {
                    folders.insert(path);
                }
                continue;
            }
            if entry.ignored {
                ignored.insert(path.clone());
            } else if entry.kind == Kind::File {
                to_find.insert(path.clone());
            }
            files.insert(path);
        }
    }
    let wanted = Arc::new(());
    let all = core.files(id, &Arc::downgrade(&wanted)).unwrap();
    let found: Vec<_> = all.find("", usize::MAX);
    assert_eq!(found.len(), to_find.len(), "{}", folder.display());
    // A list that nobody wants anymore stops right away.
    let unwanted = core.files(id, &Weak::new()).unwrap();
    assert!(unwanted.find("", 1).is_empty());
    assert_eq!(to_find, found.iter().map(|p| p.to_string()).collect());
    [files, ignored, folders]
}

/// The same answer from Git. It exits with 1 when it ignores none of them.
fn reference(folder: &Path, files: &BTreeSet<String>) -> BTreeSet<String> {
    let mut git = Command::new("git")
        .args(["check-ignore", "-z", "--stdin"])
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let list: String = files.iter().map(|f| format!("{f}\0")).collect();
    git.stdin
        .take()
        .unwrap()
        .write_all(list.as_bytes())
        .unwrap();
    let out = git.wait_with_output().unwrap();
    assert!(matches!(out.status.code(), Some(0 | 1)), "{out:?}");
    let out = String::from_utf8(out.stdout).unwrap();
    out.split_terminator('\0').map(String::from).collect()
}

fn check(folder: &Path, expected_folders: &[&str], at_least: usize) {
    let [files, ignored, folders] = marked(folder);
    assert_eq!(ignored, reference(folder, &files), "{}", folder.display());
    assert!(ignored.len() >= at_least, "{ignored:?}");
    let expected = expected_folders.iter().map(|f| f.to_string()).collect();
    assert_eq!(folders, expected, "{}", folder.display());
}

fn repository(base: &Path, name: &str, format: &[&str]) -> PathBuf {
    let dir = base.join(name);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &[&["init", "-q"], format].concat());
    write(
        &dir,
        ".gitignore",
        "*.log\n!keep.log\n/target/\nnode_modules/\ndocs/*.tmp\nvendor/\n**/deep/x\nCaSe.txt\nç.txt\n",
    );
    for name in [
        "a.log",
        "keep.log",
        "tracked.log",
        "main.rs",
        "target/debug/app",
        "target/.gitignore",
        "sub/target/x",
        "sub/node_modules/p/index.js",
        "sub/again.log",
        "sub/deep/x",
        "docs/a.tmp",
        "docs/in/a.tmp",
        "docs/.gitignore",
        "vendor/lib/tracked.c",
        "vendor/lib/new.c",
        "vendor/other/new.c",
        "case.txt",
        "ç.txt",
        "local.only",
        "global.only",
        ".ignore",
        ".rgignore",
        "ripgrep.txt",
    ] {
        write(&dir, name, "x\n");
    }
    // Neither can bring back what is in a folder that is ignored already.
    write(&dir, "target/.gitignore", "!debug/\n!app\n");
    write(&dir, "docs/.gitignore", "!a.tmp\n/in/\n");
    write(&dir, ".ignore", "ripgrep.txt\n");
    write(&dir, ".rgignore", "ripgrep.txt\n");
    write(&dir, ".git/info/exclude", "local.only\n");
    git(
        &dir,
        &[
            "add",
            "-f",
            "tracked.log",
            "vendor/lib/tracked.c",
            "main.rs",
            ".gitignore",
        ],
    );
    git(&dir, &["commit", "-q", "-m", "first"]);
    link("target", &dir.join("link-target"), true);
    // Git does not follow a link to read the rules.
    write(&dir, "linked/rules", "x\n");
    write(&dir, "linked/x", "x\n");
    link("rules", &dir.join("linked/.gitignore"), false);
    dir
}

#[test]
fn marks_what_git_ignores() {
    let base = TempDir::new("ignore");
    let home = base.0.join("home");
    write(&home, ".gitconfig", "[include]\npath = more.txt\n");
    write(&home, "more.txt", "[core]\nexcludesFile = ~/rules.txt\n");
    write(&home, "rules.txt", "global.only\n!a.log\n");
    // SAFETY: the only test of this process, before any thread of its own.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("GIT_CONFIG_GLOBAL", home.join(".gitconfig"));
    }

    let folders = [
        "docs/in",
        "sub/node_modules",
        "sub/node_modules/p",
        "target",
        "target/debug",
        "vendor/other",
    ];
    let dir = repository(&base.0, "repo", &[]);
    // A repository inside another follows its own rules.
    fs::create_dir_all(dir.join("inner")).unwrap();
    git(&dir.join("inner"), &["init", "-q"]);
    write(&dir, "inner/b.log", "x\n");
    let before = snapshot(&base.0);
    let [files, ignored, dirs] = marked(&dir);
    let mut outer = files.clone();
    outer.remove("inner/b.log");
    assert!(files.contains("inner/b.log") && !ignored.contains("inner/b.log"));
    assert_eq!(ignored, reference(&dir, &outer));
    assert!(ignored.len() >= 10, "{ignored:?}");
    assert_eq!(dirs, folders.iter().map(|f| f.to_string()).collect());
    // Opened below the repository, the rules above it still apply.
    check(&dir.join("sub"), &["node_modules", "node_modules/p"], 3);
    check(&dir.join("target"), &["debug"], 2);
    assert_eq!(before, snapshot(&base.0), "reading changed something");

    let sha256 = repository(&base.0, "sha256", &["--object-format=sha256"]);
    check(&sha256, &folders, 10);

    let split = repository(&base.0, "split", &[]);
    git(&split, &["update-index", "--split-index"]);
    git(&split, &["add", "-f", "a.log"]);
    check(&split, &folders, 9);

    // In a worktree, `.git` is a file and `info/exclude` is in the main repository.
    git(&split, &["worktree", "add", "-q", "../tree"]);
    let tree = base.0.join("tree");
    write(&tree, "local.only", "x\n");
    write(&tree, "b.log", "x\n");
    check(&tree, &[], 2);

    // The configuration of the repository wins over the one of the person.
    write(&base.0, "own.txt", "own.only\n");
    git(
        &tree,
        &[
            "config",
            "core.excludesFile",
            base.0.join("own.txt").to_str().unwrap(),
        ],
    );
    write(&tree, "own.only", "x\n");
    write(&tree, "global.only", "x\n");
    check(&tree, &[], 3);

    // An index that cannot be read says nothing about what is tracked, so nothing is marked.
    write(&sha256, ".git/index", "broken");
    assert_eq!(marked(&sha256)[1], BTreeSet::new());

    // Without Git, the rules have no effect.
    let plain = base.0.join("plain");
    write(&plain, ".gitignore", "*.log\n");
    write(&plain, "a.log", "x\n");
    assert_eq!(marked(&plain)[1], BTreeSet::new());

    // The person may keep the commits that the blame ignores outside the repository.
    let dir = repository(&base.0, "blamed", &["--object-format=sha256"]);
    for text in ["one two\n", "    one two\n"] {
        write(&dir, "blamed.txt", text);
        git(&dir, &["add", "blamed.txt"]);
        git(&dir, &["commit", "-q", "-m", "One"]);
    }
    let last = String::from_utf8(git(&dir, &["rev-parse", "HEAD"])).unwrap();
    write(&home, "commits", &last);
    let core = Core::default();
    let id = core.open_picked(&dir).unwrap();
    let file = RelPath::root().follow("blamed.txt").unwrap().0;
    let plain = blame::ours(&core, id, &file).unwrap().unwrap();
    assert!(last.starts_with(&plain[0][..7]));
    write(&home, "more.txt", "[blame]\nignoreRevsFile = ~/commits\n");
    let ours = blame::ours(&core, id, &file).unwrap().unwrap();
    assert_ne!(ours, plain);
    assert_eq!(ours, blame::theirs(&dir, "blamed.txt"));
}
