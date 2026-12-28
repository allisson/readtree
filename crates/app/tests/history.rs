//! Reads the commits of a repository in the real window (docs/spec.md, section 4.6).
//!
//! `cargo test --features driver --test history`. With `HISTORY_PICTURES` set to a folder, it saves pictures
//! of the window there.

#[allow(dead_code)]
#[path = "../../core/tests/common/mod.rs"]
mod common;
mod driver;

use common::{TempDir, git, snapshot};
use driver::{APP, App, KEY, set_home};
use serde_json::Value;
use std::fs;
use std::io::Write as _;
use std::process::{Command, Stdio};

fn picture(app: &mut App, name: &str) {
    if let Ok(folder) = std::env::var("HISTORY_PICTURES") {
        app.tell("wait 500");
        app.tell(&format!("screenshot {folder}/{name}.png"));
    }
}

#[test]
fn a_commit_opens_the_diff_of_each_file() {
    let dir = TempDir::new("history");
    let home = TempDir::new("history-home");
    let repo = dir.0.join("repo");
    fs::create_dir_all(repo.join("src")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let commit = |file: &str, text: &str, message: &str| {
        fs::write(repo.join(file), text).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let hash = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
        String::from_utf8(hash).unwrap().trim().to_string()
    };
    // More than come at a time.
    let mut import = Command::new("git");
    import.args(["fast-import", "--quiet"]).current_dir(&repo);
    let mut import = import.stdin(Stdio::piped()).spawn().unwrap();
    let mut old = import.stdin.take().unwrap();
    for n in 0..130 {
        let (text, message) = (format!("{n}\n"), format!("Number {n}"));
        let (size, length, date) = (text.len(), message.len(), 1_700_000_000 + n);
        writeln!(
            old,
            "commit refs/heads/main\ncommitter t <t@t> {date} +0000\ndata {length}\n{message}\n\
             M 100644 inline a.txt\ndata {size}\n{text}"
        )
        .unwrap();
    }
    drop(old);
    assert!(import.wait().unwrap().success());
    git(&repo, &["reset", "-q", "--hard"]);
    let long = "A line of the message.\n".repeat(40);
    fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
    let hash = commit(
        "a.txt",
        "one\ntwo\n",
        &format!("Change two files\n\n{long}"),
    );
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    app.tell("click role:tab label:History");
    let row = |label: &str| format!("find role:listitem label:'{label}'");
    let first = |e: &Value| e["label"].as_str().unwrap_or_default().to_string();
    app.until("find role:listitem", |e| {
        first(e).starts_with("Change two files, t, ")
    });
    // The arrows show each commit, and Tab goes to its message and to its files.
    app.tell("key tab down down");
    let message = "find role:group id:message";
    app.until(message, |e| e["label"] == "Number 129");
    app.tell("key up");
    app.until(message, |e| {
        first(e).starts_with("Change two files\n\nA line")
    });
    app.until(&row("src/main.rs, Added"), |e| !e.is_null());
    app.tell("key tab pagedown");
    app.tell("key tab down enter");
    let group = "find role:group label:'2 lines added, 1 removed'";
    app.until(group, |e| !e.is_null());
    let tab = |name: &str| format!("find role:tab label:'{name}'");
    app.until(&tab(&format!("a.txt ({hash})")), |e| !e.is_null());
    picture(&mut app, "commit");
    // The next file takes the temporary tab.
    app.tell("key down enter");
    app.until(&tab(&format!("main.rs ({hash})")), |e| !e.is_null());
    assert_eq!(app.tell(&tab(&format!("a.txt ({hash})")))["count"], 0);
    // The older ones come when the list gets near its end.
    app.tell("key shift-tab shift-tab");
    for _ in 0..13 {
        app.tell(&format!("key{}", " down".repeat(10)));
        app.tell("wait 50");
    }
    app.until(message, |e| e["label"] == "Number 0");
    app.until(&row("a.txt, Added"), |e| !e.is_null());
    assert_eq!(before, snapshot(&dir.0));

    // A new commit shows by itself, and the selected one stays.
    app.tell(&format!("key {KEY}-w"));
    commit("a.txt", "new\n", "The new one");
    app.tell("wait 2000");
    app.until(message, |e| e["label"] == "Number 0");
    // Another branch does not have it.
    git(&repo, &["switch", "-q", "--orphan", "other"]);
    app.until("find role:group label:'No commits yet.'", |e| !e.is_null());
    app.until(message, Value::is_null);
    picture(&mut app, "empty");
}

#[test]
fn a_folder_without_git_has_no_history() {
    let dir = TempDir::new("no-history");
    let home = TempDir::new("no-history-home");
    fs::write(dir.0.join("a.txt"), "a\n").unwrap();
    let mut command = Command::new(APP);
    command.arg(&dir.0);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:tab label:History");
    app.until("find role:group id:history", |e| {
        let text = e["label"].as_str().unwrap_or_default();
        text.starts_with("This folder is not a Git repository.")
    });
}
