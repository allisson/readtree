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
    // The arrows show each commit, and Tab goes to its message and to its files. The branches and the text come first.
    app.tell("key tab tab tab tab down down");
    let message = "find role:group id:message";
    app.until(message, |e| e["label"] == "Number 129");
    app.tell("key up");
    app.until(message, |e| {
        first(e).starts_with("Change two files\n\nA line")
    });
    app.until(&row("src/main.rs, Added"), |e| !e.is_null());
    app.tell("key tab pagedown");
    // The start of the hash comes between the message and the files, and copies all of it.
    app.tell("key tab enter");
    let whole = String::from_utf8(git(&repo, &["rev-parse", "HEAD"])).unwrap();
    let copied = format!("Copied: {}", whole.trim());
    app.until("find role:status id:notice", |e| e["label"] == *copied);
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
    app.tell("key shift-tab shift-tab shift-tab");
    for _ in 0..13 {
        app.tell(&format!("key{}", " down".repeat(10)));
        app.tell("wait 50");
    }
    app.until(message, |e| e["label"] == "Number 0");
    app.until(&row("a.txt, Added"), |e| !e.is_null());

    // A text finds the old ones too, without a difference between upper and lower case.
    app.tell("key shift-tab");
    app.tell("type 'NUMBER 7'");
    app.until("find role:listitem", |e| {
        first(e).starts_with("Number 79, ")
    });
    app.until(message, Value::is_null);
    app.tell(&format!("key {KEY}-a"));
    app.tell("type nothing");
    app.until("find role:group label:'No commit found.'", |e| !e.is_null());
    app.tell(&format!("key {KEY}-a"));
    app.tell(&format!("type {hash}"));
    app.until("find role:listitem", |e| {
        first(e).starts_with("Change two files, t, ")
    });
    // So does the whole one, which was copied.
    app.tell(&format!("key {KEY}-a backspace"));
    app.until("find role:listitem nth=1", |e| !e.is_null());
    app.tell(&format!("key {KEY}-v"));
    app.until("find role:textinput", |e| e["value"] == whole.trim());
    app.until("find role:listitem nth=1", Value::is_null);
    app.until("find role:listitem", |e| {
        first(e).starts_with("Change two files, t, ")
    });
    app.tell("key tab down");
    app.until(message, |e| first(e).starts_with("Change two files"));
    picture(&mut app, "find");
    // An empty field brings the others back, and the selected one stays.
    app.tell(&format!("key shift-tab {KEY}-a backspace"));
    app.until("find role:listitem nth=1", |e| {
        first(e).starts_with("Number 129, ")
    });
    app.until(message, |e| first(e).starts_with("Change two files"));
    app.tell("type 'number 0'");
    app.until("find role:listitem", |e| first(e).starts_with("Number 0, "));
    app.tell("key tab down");
    app.until(message, |e| e["label"] == "Number 0");
    assert_eq!(before, snapshot(&dir.0));

    // A new commit shows by itself, and the selected one stays.
    app.tell(&format!("key {KEY}-w"));
    commit("a.txt", "new\n", "The new one");
    app.tell("wait 2000");
    app.until(message, |e| e["label"] == "Number 0");
    app.tell("click role:textinput label:'Find by message, author or hash'");
    app.tell(&format!("key {KEY}-a backspace"));
    app.until("find role:listitem", |e| {
        first(e).starts_with("The new one, ")
    });
    app.tell("key tab down");
    app.until(message, |e| e["label"] == "The new one");
    // Another branch does not have it.
    git(&repo, &["switch", "-q", "--orphan", "other"]);
    app.until("find role:group label:'No commits yet.'", |e| !e.is_null());
    app.until(message, Value::is_null);
    picture(&mut app, "empty");
}

#[test]
fn the_selected_commit_stays_on_the_screen() {
    let dir = TempDir::new("selected");
    let home = TempDir::new("selected-home");
    let repo = dir.0.join("repo");
    fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    for n in 0..20 {
        let message = format!("Number {n}");
        git(&repo, &["commit", "-q", "--allow-empty", "-m", &message]);
    }
    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    app.tell("click role:tab label:History");
    app.until("find role:listitem nth=7", |e| !e.is_null());
    let is = |e: &Value| {
        e["label"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Number 12, ")
    };
    app.until("find role:listitem nth=7", is);
    app.tell("click role:listitem nth=7");
    let message = "find role:group id:message";
    app.until(message, |e| e["label"] == "Number 12");
    // The message takes half of the panel, and then less.
    for size in ["1000 700", "1000 500", "1000 800"] {
        app.tell(&format!("resize {size}"));
        app.tell("wait 500");
        let below = app.tell(message)["elements"][0]["bounds"]["y"].as_f64();
        let field = &app.tell("find role:textinput")["elements"][0]["bounds"];
        let above = field["y"].as_f64().unwrap() + field["height"].as_f64().unwrap();
        let rows = app.tell("find role:listitem");
        let rows = rows["elements"].as_array().unwrap();
        let row = &rows.iter().find(|e| is(e)).expect(size)["bounds"];
        let (y, height) = (row["y"].as_f64().unwrap(), row["height"].as_f64().unwrap());
        assert!(y >= above && y + height <= below.unwrap(), "{size}: {row}");
    }
    picture(&mut app, "selected");
}

#[test]
fn two_branches_are_compared() {
    let dir = TempDir::new("branches");
    let home = TempDir::new("branches-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let commit = |file: &str, text: &str, message: &str| {
        fs::write(repo.join(file), text).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let hash = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
        String::from_utf8(hash).unwrap().trim().to_string()
    };
    let from = commit("a.txt", "one\n", "First");
    git(&repo, &["switch", "-q", "-c", "feature/tides"]);
    commit("a.txt", "two\n", "Change a");
    let to = commit("b.txt", "b\n", "Add b");
    git(&repo, &["switch", "-q", "main"]);
    commit("only-main.txt", "m\n", "Only in main");
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    app.tell("click role:tab label:History");
    let row = |label: &str| format!("find role:listitem label:'{label}'");
    let starts = |app: &mut App, text: &str| {
        for _ in 0..100 {
            let found = app.tell("find role:listitem");
            let mut all = found["elements"].as_array().unwrap().iter();
            if all.any(|e| e["label"].as_str().is_some_and(|l| l.starts_with(text))) {
                return;
            }
            app.tell("wait 100");
        }
        panic!("no row with {text}");
    };
    starts(&mut app, "Only in main, ");
    // All from the keyboard: the branch, by part of its name, and then the other one.
    app.tell("key tab enter");
    app.until(&row("feature/tides"), |e| !e.is_null());
    picture(&mut app, "branches");
    app.tell("type tides");
    app.tell("wait 300");
    app.tell("key enter");
    starts(&mut app, "Add b, ");
    app.tell("key tab enter");
    app.until(&row("main"), |e| !e.is_null());
    app.tell("type main");
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&row("All the changes"), |e| !e.is_null());
    // What only `main` has is not there.
    app.until(&row("b.txt, Added"), |e| !e.is_null());
    app.until(&row("a.txt, Modified"), |e| !e.is_null());
    assert_eq!(app.tell(&row("only-main.txt, Deleted"))["count"], 0);
    // With a text, only the commits show, and everything comes back without it.
    app.tell("key tab");
    app.tell("type CHANGE");
    app.until(&row("All the changes"), Value::is_null);
    starts(&mut app, "Change a, ");
    app.until(&row("b.txt, Added"), Value::is_null);
    app.tell(&format!("key {KEY}-a backspace"));
    app.until(&row("All the changes"), |e| !e.is_null());
    app.until(&row("b.txt, Added"), |e| !e.is_null());
    app.tell("key tab tab tab down enter");
    let tab = format!("find role:tab label:'a.txt ({from}..{to})'");
    app.until(&tab, |e| !e.is_null());
    let group = "find role:group label:'1 line added, 1 removed'";
    app.until(group, |e| !e.is_null());
    picture(&mut app, "compare");
    assert_eq!(before, snapshot(&dir.0));

    // A new tag shows by itself, and takes the place of a branch.
    git(&repo, &["tag", "-a", "-m", "One", "v1", "feature/tides~1"]);
    app.tell("wait 2000");
    app.tell("key shift-tab shift-tab shift-tab shift-tab enter");
    app.until(&row("v1 (tag)"), |e| !e.is_null());
    app.tell("type v1");
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&row("a.txt, Modified"), Value::is_null);
    app.until(&row("b.txt, Added"), |e| !e.is_null());
    picture(&mut app, "tag");
    app.tell("key enter");
    app.until(&row("main"), |e| !e.is_null());
    app.tell("type main");
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&row("a.txt, Modified"), |e| !e.is_null());
    // So does any commit, by the start of its hash, in any case. The field keeps it when a branch comes.
    let middle = git(&repo, &["rev-parse", "feature/tides~1"]);
    let middle = String::from_utf8(middle).unwrap()[..7].to_string();
    app.tell("key enter");
    app.until(&row("main"), |e| !e.is_null());
    app.tell(&format!("type {}", middle.to_uppercase()));
    app.until(&row(&format!("{middle} Change a")), |e| !e.is_null());
    app.tell("wait 300");
    picture(&mut app, "commit");
    // Leaving without a choice keeps the one of before.
    app.tell("key escape");
    let chosen = "find role:combobox label:'Compare with'";
    app.until(chosen, |e| e["value"] == "Compare with: main");
    app.tell("key enter");
    app.until(&row("main"), |e| !e.is_null());
    app.tell(&format!("type {middle}"));
    app.until(&row(&format!("{middle} Change a")), |e| !e.is_null());
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&row("a.txt, Modified"), Value::is_null);
    app.until(&row("b.txt, Added"), |e| !e.is_null());
    git(&repo, &["branch", "another", "main"]);
    app.tell("wait 1500");
    app.tell("key enter");
    app.until(&row("another"), |e| !e.is_null());
    app.until(&row(&middle), |e| !e.is_null());
    app.tell("type main");
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&row("a.txt, Modified"), |e| !e.is_null());

    // The comparison follows the branches.
    git(&repo, &["merge", "-q", "-m", "Join", "feature/tides"]);
    let nothing = "The first one has no commit that the other one does not have.";
    app.until(&format!("find role:group label:'{nothing}'"), |e| {
        !e.is_null()
    });
    git(&repo, &["branch", "-q", "-D", "feature/tides"]);
    let gone = "This branch or tag does not exist anymore. Choose another one.";
    app.until(&format!("find role:group label:'{gone}'"), |e| !e.is_null());
    picture(&mut app, "gone");
}

#[test]
fn a_file_has_its_own_history() {
    let dir = TempDir::new("file-history");
    let home = TempDir::new("file-history-home");
    let repo = dir.0.join("repo");
    fs::create_dir_all(repo.join("src")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let commit = |message: &str| {
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let hash = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
        String::from_utf8(hash).unwrap().trim().to_string()
    };
    let lines = "one\ntwo\nthree\nfour\nfive\n";
    fs::write(repo.join("old.txt"), lines).unwrap();
    commit("Start");
    git(&repo, &["branch", "side"]);
    fs::write(repo.join("a.txt"), "a\n").unwrap();
    commit("Another file");
    git(&repo, &["mv", "old.txt", "src/new.txt"]);
    fs::write(repo.join("a.txt"), "b\n").unwrap();
    let renamed = commit("Rename");
    fs::write(repo.join("untracked.txt"), "u\n").unwrap();
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    let there = |e: &Value| !e.is_null();
    let row = |label: &str| format!("find role:listitem label:'{label}'");
    let starts = |text: &'static str| {
        move |e: &Value| e["label"].as_str().is_some_and(|l| l.starts_with(text))
    };
    let nth = |n: usize| format!("find role:listitem nth={n}");
    // Another branch, and a text, which the history of a file does not use.
    app.tell("click role:tab label:History");
    app.until(&nth(0), starts("Rename, "));
    app.tell("key tab enter");
    app.until(&row("side"), there);
    app.tell("type side");
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&nth(0), starts("Start, "));
    app.tell("key tab tab");
    app.tell("type nothing");
    app.until("find role:group label:'No commit found.'", there);

    app.tell(&format!("key {KEY}-p"));
    app.tell("wait 500");
    app.tell("type new.txt");
    app.tell("wait 300");
    app.tell("key enter");
    // The click would go to the window that is still closing.
    app.tell("wait 500");
    let button = "role:button label:'History of this file'";
    app.until(&format!("find {button}"), there);
    // It opens the panel, even a hidden one, and the keyboard goes to the list.
    app.tell(&format!("key {KEY}-b"));
    app.until("find role:tab label:History", Value::is_null);
    app.tell(&format!("click {button}"));
    let path = "find role:group id:history-file";
    app.until(path, |e| e["label"] == "src/new.txt");
    app.until(&nth(0), starts("Rename, "));
    app.until(&nth(1), starts("Start, "));
    app.until(&nth(2), Value::is_null);
    app.tell("key down");
    let message = "find role:group id:message";
    app.until(message, |e| e["label"] == "Rename");
    // All the files are there, and the one of the list is the selected one.
    app.until(&row("a.txt, Modified"), there);
    app.until(&row("src/new.txt, Renamed from old.txt"), there);
    picture(&mut app, "file");
    app.tell("key tab tab tab enter");
    app.until(&format!("find role:tab label:'new.txt ({renamed})'"), there);
    // The text looks only in these.
    app.tell("click role:textinput label:'Find by message, author or hash'");
    app.tell("type a");
    app.until(&nth(0), starts("Rename, "));
    app.until(&nth(1), starts("Start, "));
    app.tell("type nother");
    app.until("find role:group label:'No commit found.'", there);

    // The branch of before comes back, and the keyboard stays in the panel.
    app.tell("key shift-tab enter");
    app.until(path, Value::is_null);
    app.until(&nth(0), starts("Start, "));
    app.until(&nth(1), Value::is_null);
    app.tell("key down");
    app.until(message, |e| e["label"] == "Start");

    app.tell("click role:tab label:Files");
    app.until("find role:treeitem label:untracked.txt", there);
    app.tell("click role:treeitem label:untracked.txt");
    app.until("find role:tab label:untracked.txt", there);
    app.tell(&format!("click {button}"));
    app.until("find role:group label:'No commit has this file.'", there);
    picture(&mut app, "no-file");
    assert_eq!(before, snapshot(&dir.0));
    // A new commit shows by itself.
    commit("Now it is there");
    app.until(&nth(0), starts("Now it is there, "));
}

#[test]
fn a_file_shows_as_it_was_in_a_commit() {
    let dir = TempDir::new("version");
    let home = TempDir::new("version-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let commit = |message: &str| {
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let hash = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
        String::from_utf8(hash).unwrap().trim().to_string()
    };
    fs::write(repo.join("gone.txt"), "gone\n").unwrap();
    let first = commit("First");
    fs::remove_file(repo.join("gone.txt")).unwrap();
    fs::write(repo.join("main.rs"), "fn old() {}\n").unwrap();
    fs::write(repo.join("note.md"), "# Old\n").unwrap();
    let second = commit("Second");
    fs::write(repo.join("main.rs"), "fn now() {}\n").unwrap();
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    let there = |e: &Value| !e.is_null();
    let tab = |name: &str| format!("find role:tab label:'{name}'");
    let editor = "find role:multilinetextinput";
    app.tell("click role:tab label:History");
    app.until("find role:listitem", there);
    app.tell("click role:listitem nth=0");
    let open = |app: &mut App, row: &str| {
        let row = format!("role:listitem label:'{row}'");
        app.until(&format!("find {row}"), there);
        app.tell(&format!("click {row}"));
        app.until("find role:button label:'View version'", there);
        app.tell("wait 300");
    };
    open(&mut app, "main.rs, Added");
    // The names show when there is room for them, which comes from the side panel: the screen may
    // be too small for a large window.
    for (width, named) in [(1000, true), (760, false)] {
        app.tell(&format!("resize {width} 700"));
        // Hides the side panel, and then shows it again.
        app.tell(&format!("key {KEY}-b"));
        for button in ["History of this file", "View version"] {
            app.until(&format!("find role:button label:'{button}'"), |e| {
                (e["bounds"]["width"].as_f64().unwrap_or(0.) > 40.) == named
            });
        }
        picture(&mut app, &format!("names-{width}"));
    }
    app.tell("resize 1000 700");
    picture(&mut app, "version-button");
    app.tell("click role:button label:'View version'");
    app.until(&tab(&format!("main.rs at {second}")), there);
    app.until(editor, |e| {
        e["value"] == "fn old() {}\n" && e["focused"] == true
    });
    picture(&mut app, "version");
    // It is only to read, and nothing in it changes.
    app.tell(&format!("key {KEY}-e"));
    app.tell("wait 500");
    app.tell("type x");
    app.tell("wait 300");
    app.until(editor, |e| e["value"] == "fn old() {}\n");
    app.until("find role:button label:Blame", there);
    assert_eq!(app.tell("find role:group id:line-commit")["count"], 0);
    for button in ["View changes", "Read-only"] {
        let found = app.tell(&format!("find role:button label:'{button}'"));
        assert_eq!(found["count"], 0, "{button}");
    }
    // The changes that it came from are still there, and the next version takes its tab.
    let changes = tab(&format!("main.rs ({second})"));
    app.until(&changes, there);
    // A document would have the images and the links of now.
    open(&mut app, "note.md, Added");
    app.tell("click role:button label:'View version'");
    app.until(&tab(&format!("note.md at {second}")), there);
    app.until(editor, |e| e["value"] == "# Old\n");
    assert_eq!(app.tell("find role:tab label:Reading")["count"], 0);
    // The last version of a deleted file is the one of the commit before.
    open(&mut app, "gone.txt, Deleted");
    assert_eq!(app.tell("find role:button label:'View file'")["count"], 0);
    app.tell("click role:button label:'View version'");
    app.until(&tab(&format!("gone.txt at {first}")), there);
    app.until(editor, |e| e["value"] == "gone\n");
    assert_eq!(before, snapshot(&dir.0));
    // It does not follow the disk.
    fs::write(repo.join("gone.txt"), "back\n").unwrap();
    app.tell("wait 1500");
    app.until(editor, |e| e["value"] == "gone\n");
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

#[test]
fn a_renamed_file_is_one_change() {
    let dir = TempDir::new("renamed");
    let home = TempDir::new("renamed-home");
    let repo = dir.0.join("repo");
    fs::create_dir_all(repo.join("src")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let lines = "one\ntwo\nthree\nfour\nfive\n";
    fs::write(repo.join("src/old.txt"), lines).unwrap();
    fs::write(repo.join("moved.txt"), lines.repeat(2)).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "First"]);
    git(&repo, &["mv", "src/old.txt", "src/new.txt"]);
    git(&repo, &["mv", "moved.txt", "src/moved.txt"]);
    fs::write(repo.join("src/new.txt"), format!("{lines}six\n")).unwrap();
    git(&repo, &["add", "-A"]);
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    app.tell("click role:tab label:Changes");
    let row = |label: &str| format!("role:listitem label:'{label}'");
    let group = |label: &str| format!("find role:group label:'{label}'");
    let there = |e: &Value| !e.is_null();
    // One with the same content has no lines, and says what changed.
    let moved = row("Staged: src/moved.txt, Renamed from moved.txt");
    app.until(&format!("find {moved}"), there);
    app.tell(&format!("click {moved}"));
    app.until(&group("Renamed from moved.txt"), there);
    picture(&mut app, "moved");
    let new = row("Staged: src/new.txt, Renamed from src/old.txt");
    app.tell(&format!("click {new}"));
    app.until(&group("Renamed from src/old.txt"), there);
    app.until(&group("1 line added, 0 removed"), there);
    picture(&mut app, "renamed");
    assert_eq!(before, snapshot(&dir.0));

    // After the commit, the open tab has nothing left to compare, and the history has the same change.
    git(&repo, &["commit", "-q", "-m", "Rename"]);
    app.until(&group("Renamed from src/old.txt"), Value::is_null);
    app.until(&group("1 line added, 0 removed"), Value::is_null);
    app.tell("click role:tab label:History");
    app.until("find role:listitem", there);
    app.tell("click role:listitem nth=0");
    let new = row("src/new.txt, Renamed from src/old.txt");
    app.until(&format!("find {new}"), there);
    app.tell(&format!("click {new}"));
    app.until(&group("Renamed from src/old.txt"), there);
    app.until(&group("1 line added, 0 removed"), there);
    picture(&mut app, "renamed-commit");
}

#[test]
fn each_line_shows_its_commit() {
    let dir = TempDir::new("line-commits");
    let home = TempDir::new("line-commits-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let commit = |message: &str| {
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let hash = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
        String::from_utf8(hash).unwrap().trim().to_string()
    };
    let lines = |second: &str| {
        let rest: String = (3..60).map(|n| format!("line {n}\n")).collect();
        format!("one\n{second}\n{rest}")
    };
    fs::write(repo.join("old.txt"), lines("two")).unwrap();
    fs::write(repo.join("read.md"), "# Title\n").unwrap();
    commit("Start");
    git(&repo, &["mv", "old.txt", "new.txt"]);
    fs::write(repo.join("new.txt"), lines("TWO")).unwrap();
    let renamed = commit("Rename and change");
    let on_disk = lines("TWO").replace("line 3\n", "changed\n");
    fs::write(repo.join("new.txt"), &on_disk).unwrap();
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1200 700");
    let there = |e: &Value| !e.is_null();
    let button = "role:button label:Blame";
    // A document has no lines until its source shows.
    app.until("find role:treeitem label:read.md", there);
    app.tell("click role:treeitem label:read.md");
    app.until("find id:document", there);
    assert_eq!(app.tell(&format!("find {button}"))["count"], 0);
    app.tell("click role:tab label:Source");
    app.until(&format!("find {button}"), there);

    app.tell("click role:treeitem label:new.txt");
    app.until("find role:button label:'View changes'", there);
    app.tell(&format!("click {button}"));
    let bar = "find role:group id:line-commit";
    let starts = |text: &'static str| {
        move |e: &Value| e["label"].as_str().is_some_and(|l| l.starts_with(text))
    };
    app.until(bar, starts("Start · t · "));
    // The cursor goes through the lines from the keyboard.
    app.tell("key down");
    app.until(bar, starts("Rename and change · t · "));
    picture(&mut app, "blame");
    // Only one test of this file copies, because they run together and the clipboard is of the whole system.
    let copy = format!("find role:button label:'Copy the hash {renamed}'");
    app.until(&copy, there);
    app.tell("key down");
    app.until(bar, |e| e["label"] == "Not committed yet");
    app.until(&copy, Value::is_null);
    assert_eq!(app.tell("find role:button label:'View commit'")["count"], 0);
    // The empty line at the end goes with the one before.
    app.tell(&format!(
        "key {}",
        if cfg!(target_os = "macos") {
            "cmd-down"
        } else {
            "ctrl-end"
        }
    ));
    app.until(bar, starts("Start · t · "));
    picture(&mut app, "blame-end");
    assert_eq!(before, snapshot(&dir.0));

    // It follows the disk and the commits.
    fs::write(repo.join("new.txt"), format!("{on_disk}last\n")).unwrap();
    app.until(bar, |e| e["label"] == "Not committed yet");
    commit("The last one");
    app.until(bar, starts("The last one · t · "));

    // The diff has the name that the file had before.
    app.tell(&format!(
        "key {}",
        if cfg!(target_os = "macos") {
            "cmd-up"
        } else {
            "ctrl-home"
        }
    ));
    app.tell("key down");
    app.until(bar, starts("Rename and change · t · "));
    app.tell("click role:button label:'View commit'");
    app.until(&format!("find role:tab label:'new.txt ({renamed})'"), there);
    app.until("find role:group label:'Renamed from old.txt'", there);
    // The other tab still shows them, until the button hides them.
    app.tell("click role:tab label:new.txt");
    app.until(bar, starts("Rename and change · t · "));

    // With that commit ignored, the line has the one before it.
    let notice = "Could not read the commits to ignore";
    let hash = git(&repo, &["rev-parse", &renamed]);
    fs::write(repo.join(".git-blame-ignore-revs"), hash).unwrap();
    app.until(bar, starts("Start · t · "));
    let label = app.tell(bar)["elements"].to_string();
    assert!(!label.contains(notice), "{label}");
    git(&repo, &["config", "blame.ignoreRevsFile", "nothing"]);
    app.until(bar, |e| {
        e["label"].as_str().is_some_and(|l| l.ends_with(notice))
    });
    app.until(bar, starts("Start · t · "));
    picture(&mut app, "blame-ignored");
    app.tell(&format!("click {button}"));
    app.until(bar, Value::is_null);
}

#[test]
fn a_line_goes_to_the_blame_from_before_its_commit() {
    let dir = TempDir::new("blame-before");
    let home = TempDir::new("blame-before-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let commit = |name: &str, start: &str, message: &str| {
        let rest: String = (3..60).map(|n| format!("line {n}\n")).collect();
        fs::write(repo.join(name), format!("{start}{rest}")).unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", message]);
        let hash = git(&repo, &["rev-parse", "--short=7", "HEAD"]);
        String::from_utf8(hash).unwrap().trim().to_string()
    };
    let first = commit("old.txt", "one\ntwo\n", "Start");
    let second = commit("old.txt", "one\nsecond\n", "Second");
    git(&repo, &["mv", "old.txt", "new.txt"]);
    commit("new.txt", "top\none\nthird\n", "Third");
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1200 700");
    let there = |e: &Value| !e.is_null();
    let bar = "find role:group id:line-commit";
    let starts = |text: &'static str| {
        move |e: &Value| e["label"].as_str().is_some_and(|l| l.starts_with(text))
    };
    let button = "role:button label:'Blame before'";
    let tab = |name: &str| format!("find role:tab label:'{name}'");
    app.until("find role:treeitem label:new.txt", there);
    app.tell("click role:treeitem label:new.txt");
    app.until("find role:button label:Blame", there);
    app.tell("click role:button label:Blame");
    app.until(bar, starts("Third · t · "));
    app.tell("key down down");
    app.until(bar, starts("Third · t · "));
    picture(&mut app, "before");
    // The name and the number of the line are the ones that it had. Only this line is of that commit.
    app.tell(&format!("click {button}"));
    app.until(&tab(&format!("old.txt at {second}")), there);
    app.until(bar, starts("Second · t · "));
    app.until("find role:multilinetextinput", |e| e["focused"] == true);
    picture(&mut app, "before-second");
    app.tell("key up");
    app.until(bar, starts("Start · t · "));
    // Nothing is older than the first commit.
    app.until(&format!("find {button}"), |e| e["disabled"] == true);
    app.tell("key down");
    app.until(bar, starts("Second · t · "));
    app.until(&format!("find {button}"), |e| e["disabled"] != true);
    app.tell(&format!("click {button}"));
    app.until(&tab(&format!("old.txt at {first}")), there);
    app.until(bar, starts("Start · t · "));
    // The way back has the same lines.
    let back = if cfg!(target_os = "macos") {
        "ctrl--"
    } else {
        "alt-left"
    };
    app.tell(&format!("key {back}"));
    app.until(bar, starts("Second · t · "));
    app.tell(&format!("key {back}"));
    app.until(bar, starts("Third · t · "));
    app.until(&tab("new.txt"), |e| e["selected"] == true);
    // The changes of the commit open from an old version too.
    app.tell(&format!(
        "click {}",
        &tab(&format!("old.txt at {second}"))[5..]
    ));
    app.until(bar, starts("Second · t · "));
    app.tell("click role:button label:'View commit'");
    app.until(&tab(&format!("old.txt ({second})")), there);
    assert_eq!(before, snapshot(&dir.0));
}
