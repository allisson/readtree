//! Uses several projects in the real window. Each one comes back as it was (docs/spec.md, P1, P2 and P4).
//!
//! `cargo test --features driver --test projects`.

#[path = "../../core/tests/common/mod.rs"]
mod common;
mod driver;

use common::{TempDir, build, git, snapshot};
use driver::{APP, App, BACK, KEY, PROJECT_MENU, set_home, settings_file};
use serde_json::Value;
use std::fs;
use std::process::Command;

#[test]
fn each_project_keeps_its_place() {
    let dir = TempDir::new("projects");
    let home = TempDir::new("projects-home");
    let (one, two) = (dir.0.join("one"), dir.0.join("two"));
    for (folder, file) in [(&one, "first.txt"), (&two, "second.txt")] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join(file), file).unwrap();
    }
    let project = build(&dir.0);
    let main = project.join("src/main.rs");
    let lines = "const A: u8 = 1;\n".repeat(300);
    let text = format!("{lines}fn f() {{\n    1;\n}}\n{lines}struct Result;\n");
    fs::write(&main, &text).unwrap();

    let mut command = Command::new(APP);
    command.args([&project, &one, &two, &one]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 500");
    let key = KEY;
    let editor = "find role:multilinetextinput";
    let file = |name: &str| format!("find role:treeitem label:{name}");
    // The last folder shows. It was given twice, and has one button.
    app.until(&file("first.txt"), |e| !e.is_null());
    assert_eq!(app.tell("find role:button label:one")["count"], 1);
    // In the first project: a folder open, a search, and a file far from its start, with the keyboard.
    app.tell(&format!("key {key}-1"));
    app.until(&file("src"), |e| !e.is_null());
    app.tell("click role:treeitem label:src");
    app.until(&file("main.rs"), |e| !e.is_null());
    app.tell(&format!("key {key}-shift-f"));
    app.tell("type 'struct R'");
    app.until("find role:listitem", |e| {
        e["label"] == "src/main.rs:604 struct Result;"
    });
    app.tell("key tab tab tab tab tab down enter");
    app.until(editor, |e| e["value"] == text.as_str());
    app.tell("wait 500");
    // The list, the tabs, the three buttons and the file.
    app.until("find role:button label:'View changes'", |e| !e.is_null());
    app.tell("key tab tab tab tab tab tab");
    let fold = "find role:button label:Fold";
    let top = |e: &Value| e["bounds"]["y"].as_f64();
    // The cursor stays at the end, and the wheel goes back to the only function, 294 lines of 23 pixels up.
    app.tell("scroll role:multilinetextinput 0 6762");
    let line = app.until(fold, |e| !e.is_null());
    // The mouse goes to another project, and the keyboard goes with it.
    app.tell("click role:button label:two");
    let second = app.until(&file("second.txt"), |e| !e.is_null());
    assert!(second.is_object());
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    assert_eq!(app.tell(editor)["count"], 0);
    app.tell("key down enter");
    app.until(editor, |e| e["value"] == "second.txt");
    // Meanwhile the text gets larger. The same line is still there, 300 lines down, in a taller text.
    app.tell("click role:button label:A+");
    app.tell(&format!("key {key}-1"));
    let back = app.until(editor, |e| e["value"] == text.as_str());
    assert_eq!(back["focused"], true);
    app.tell("wait 500");
    let near = |e: &Value| !e.is_null() && (top(e).unwrap() - top(&line).unwrap()).abs() < 40.;
    app.until(fold, near);
    // And then the file changes, after that line.
    app.tell(&format!("key {key}-3"));
    app.until(editor, |e| e["value"] == "second.txt");
    let changed = format!("{text}// changed\n");
    fs::write(&main, &changed).unwrap();
    let before = snapshot(&dir.0);
    app.tell(&format!("key {key}-1"));
    app.until(editor, |e| e["value"] == changed.as_str());
    app.until(fold, near);
    app.until("find role:listitem", |e| !e.is_null());
    app.tell("click role:tab label:Files");
    app.until(&file("main.rs"), |e| !e.is_null());
    // Closing it shows the next one, as it was.
    app.close_project();
    app.until(editor, |e| e["value"] == "second.txt" || e.is_null());
    assert_eq!(app.tell("find role:button label:two")["count"], 1);
    app.tell(&format!("key {key}-2"));
    app.until(editor, |e| e["value"] == "second.txt");
    app.tell(&format!("key {key}-3"));
    app.until(editor, |e| e["value"] == "second.txt");
    for _ in 0..2 {
        app.close_project();
    }
    app.until(&format!("find {PROJECT_MENU}"), Value::is_null);
    assert_eq!(app.tell("find role:tree")["count"], 0);
    assert_eq!(before, snapshot(&dir.0));
}

/// P8.
#[test]
fn a_project_moves_in_the_sidebar() {
    let dir = TempDir::new("order");
    let home = TempDir::new("order-home");
    let names = ["one", "two", "three"];
    let folders = names.map(|name| dir.0.join(name));
    for (folder, name) in folders.iter().zip(names) {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join(format!("{name}.txt")), name).unwrap();
    }
    let start = |folders: &[std::path::PathBuf]| {
        let mut command = Command::new(APP);
        command.args(folders);
        set_home(&mut command, &home.0);
        App::start(command)
    };
    let is_order = |app: &mut App, expected: [&str; 3]| {
        let order = |app: &mut App| {
            let mut places = names.map(|name| {
                let button = app.until(&format!("find role:button label:{name}"), |e| !e.is_null());
                (button["bounds"]["y"].as_f64().unwrap(), name)
            });
            places.sort_by(|a, b| a.0.total_cmp(&b.0));
            places.map(|(_, name)| name)
        };
        for _ in 0..50 {
            if order(app) == expected {
                return;
            }
            app.tell("wait 100");
        }
        assert_eq!(order(app), expected);
    };
    let file = |name: &str| format!("find role:treeitem label:{name}.txt");
    let mut app = start(&folders);
    app.until(&file("three"), |e| !e.is_null());
    let before = snapshot(&dir.0);
    is_order(&mut app, names);
    // With the mouse, down and then up. The project on the screen is still there.
    app.tell("drag role:button label:one role:button label:three");
    is_order(&mut app, ["two", "three", "one"]);
    assert_eq!(app.tell(&file("three"))["count"], 1);
    app.tell("drag role:button label:one role:button label:two");
    is_order(&mut app, names);
    // A click still goes to a project, and the shortcuts follow the order.
    app.tell("click role:button label:two");
    app.until(&file("two"), |e| !e.is_null());
    // From the menu, up to the start. There is nowhere else to go up.
    let up = "role:menuitem label:'Move up'";
    app.tell(&format!("click {PROJECT_MENU}"));
    app.until(&format!("find {up}"), |e| !e.is_null());
    app.tell("wait 200");
    // Open project, and then Move up.
    app.tell("key down down enter");
    is_order(&mut app, ["two", "one", "three"]);
    app.until(&format!("find {up}"), Value::is_null);
    assert_eq!(app.tell(&file("two"))["count"], 1);
    app.tell(&format!("click {PROJECT_MENU}"));
    app.until(&format!("find {up}"), |e| e["disabled"] == true);
    app.tell("key escape");
    app.until(&format!("find {up}"), Value::is_null);
    app.tell(&format!("key {KEY}-2"));
    app.until(&file("one"), |e| !e.is_null());
    app.tell("quit");
    app.child.wait().unwrap();

    let mut app = start(&[]);
    app.until(&file("one"), |e| !e.is_null());
    is_order(&mut app, ["two", "one", "three"]);
    assert_eq!(before, snapshot(&dir.0));
}

#[test]
fn a_search_reaches_every_project() {
    let dir = TempDir::new("search-all");
    let home = TempDir::new("search-all-home");
    let [one, two] = ["one", "two"].map(|name| dir.0.join(name));
    for (folder, file, content) in [
        (&one, "a.txt", "first tide10\ntide\n"),
        (&two, "b.md", "# Title\n\nother tide22\n"),
    ] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join(file), content).unwrap();
    }
    let mut command = Command::new(APP);
    command.args([&two, &one]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.until("find role:treeitem label:a.txt", |e| !e.is_null());
    let before = snapshot(&dir.0);
    let (row, editor) = ("find role:listitem", "find role:multilinetextinput");
    let field = "find role:textinput";
    let labels = |app: &mut App| -> Vec<String> {
        let rows = app.tell(row)["elements"].as_array().unwrap().clone();
        let label = |e: &Value| e["label"].as_str().unwrap().to_string();
        rows.iter().map(label).collect()
    };
    let says = |app: &mut App, expected: &[&str]| {
        for _ in 0..50 {
            if labels(app) == expected {
                return;
            }
            app.tell("wait 100");
        }
        assert_eq!(labels(app), expected);
    };
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("type 'tide\\d+$'");
    says(&mut app, &[]);
    // The second option after the term makes it a regular expression.
    app.tell("key tab tab space");
    says(&mut app, &["a.txt:1 first tide10"]);
    // The next one searches every project, the one on the screen first, with the same term.
    app.tell("key tab space");
    let both = ["one: a.txt:1 first tide10", "two: b.md:3 other tide22"];
    says(&mut app, &both);
    let term = app.until(field, |e| e["focused"] == true);
    assert_eq!(term["value"], "tide\\d+$");
    app.tell("wait 300");
    if let Ok(picture) = std::env::var("SEARCH_PICTURE") {
        app.tell(&format!("screenshot '{picture}'"));
    }
    // Only in some files, in both. The field comes after the options.
    app.tell("key tab tab tab tab");
    app.tell("type 'B .MD'");
    says(&mut app, &both[1..]);
    app.tell("type ' x'");
    says(&mut app, &[]);
    app.tell("wait 300");
    if let Ok(picture) = std::env::var("SEARCH_PICTURE") {
        app.tell(&format!("screenshot '{picture}-files.png'"));
    }
    app.tell(&format!("key {KEY}-a backspace"));
    says(&mut app, &both);
    app.tell(&format!("key {KEY}-shift-f"));
    // The result in the other project brings it to the screen, with the list and the keyboard in it.
    app.tell("key tab tab tab tab tab down down enter");
    app.until(editor, |e| e["value"] == "# Title\n\nother tide22\n");
    app.until("find role:treeitem", Value::is_null);
    says(&mut app, &both);
    app.tell("wait 500");
    app.tell("key up enter");
    app.until(editor, |e| e["value"] == "first tide10\ntide\n");
    says(&mut app, &both);
    // A project that closes takes its results with it.
    app.tell("click role:button label:two");
    says(&mut app, &both);
    app.close_project();
    says(&mut app, &both[..1]);
    // Back to only one, with the same term and files. A mistake in it finds nothing, and the search goes on after it.
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("key tab tab tab tab");
    app.tell("type 'a.t'");
    app.tell("key shift-tab space");
    says(&mut app, &["a.txt:1 first tide10"]);
    app.until(field, |e| e["focused"] == true);
    let files = "find role:textinput label:'Only in files with these words in the path'";
    app.until(files, |e| e["value"] == "a.t");
    app.tell("type 'tide('");
    says(&mut app, &[]);
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("type 'tide'");
    says(&mut app, &["a.txt:1 first tide10", "a.txt:2 tide"]);
    assert_eq!(before, snapshot(&dir.0));
}

#[test]
fn the_top_bar_follows_the_branch() {
    let dir = TempDir::new("branch");
    let home = TempDir::new("branch-home");
    let [plain, repo, tree] = ["plain", "repo", "tree"].map(|name| dir.0.join(name));
    fs::create_dir(&plain).unwrap();
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    let mut command = Command::new(APP);
    command.args([&plain, &repo]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    let branch = "find role:status";
    app.until(branch, |e| e["label"] == "main, no commits yet");
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&repo, &["switch", "-q", "-c", "other"]);
    app.until(branch, |e| e["label"] == "other");
    git(&repo, &["switch", "-q", "--detach"]);
    let hash = String::from_utf8(git(&repo, &["rev-parse", "HEAD"])).unwrap();
    let detached = format!("Detached at {}", &hash[..7]);
    app.until(branch, |e| e["label"] == detached.as_str());
    fs::write(repo.join(".git/HEAD"), "ref: refs/heads/.invalid\n").unwrap();
    app.until(branch, |e| e["label"] == "The Git branch could not be read");
    git(&repo, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    app.until(branch, |e| e["label"] == "main");
    // Without Git there is no branch. The settings keep the one of the project.
    app.tell(&format!("key {KEY}-1"));
    app.until(branch, Value::is_null);
    app.tell(&format!("key {KEY}-2"));
    app.until(branch, |e| e["label"] == "main");
    app.tell(&format!("key {KEY}-,"));
    app.until("find role:treeitem label:General", |e| !e.is_null());
    app.until(branch, |e| e["label"] == "main");
    app.tell("quit");
    app.child.wait().unwrap();

    // The `.git` of a worktree is outside it.
    let path = tree.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "in-tree", path]);
    let mut command = Command::new(APP);
    command.arg(&tree);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.until(branch, |e| e["label"] == "in-tree");
    app.tell("wait 1000");
    git(&tree, &["switch", "-q", "-c", "next"]);
    app.until(branch, |e| e["label"] == "next");
}

#[test]
fn the_changes_panel_follows_the_repository() {
    let dir = TempDir::new("changes");
    let home = TempDir::new("changes-home");
    let [plain, other] = ["plain", "other"].map(|name| dir.0.join(name));
    for folder in [&plain, &other] {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("file.txt"), "text").unwrap();
    }
    let mut command = Command::new(APP);
    command.args([&other, &plain]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:treeitem label:file.txt");
    let editor = "find role:multilinetextinput";
    app.until(editor, |e| e["value"] == "text");
    app.tell("click role:tab label:Changes");
    let says = |app: &mut App, start: &str| {
        app.until("find role:group", |e| {
            e["label"].as_str().is_some_and(|l| l.starts_with(start))
        });
    };
    says(&mut app, "This folder is not a Git repository.");
    app.until("find role:tree", Value::is_null);
    // Reading still works.
    assert_eq!(app.tell(editor)["elements"][0]["value"], "text");

    // Each project keeps its own panel, and shortcuts work after coming back to it.
    app.tell("click role:button label:other");
    app.until("find role:tree", |e| !e.is_null());
    app.tell("click role:button label:plain");
    says(&mut app, "This folder is not a Git repository.");
    // The keyboard was in a tab that no longer exists, and finds another place after it is drawn.
    app.tell("wait 300");
    app.tell(&format!("key {KEY}-shift-f"));
    app.until("find role:textinput", |e| e["focused"] == true);

    // The folder becomes a repository, and then one that cannot be read.
    app.tell("click role:tab label:Changes");
    git(&plain, &["init", "-q", "-b", "main"]);
    let row = "find role:listitem";
    app.until(row, |e| e["label"] == "Unstaged: file.txt, Untracked");
    git(&plain, &["add", "file.txt"]);
    git(&plain, &["commit", "-q", "-m", "first"]);
    says(&mut app, "No changes since the last commit.");
    app.until(row, Value::is_null);
    // The arrows go from one group to the next, and Enter opens the changes and keeps the keyboard here.
    fs::write(plain.join("staged.txt"), "staged").unwrap();
    git(&plain, &["add", "staged.txt"]);
    fs::write(plain.join("file.txt"), "changed").unwrap();
    app.until(row, |e| e["label"] == "Unstaged: file.txt, Modified");
    let staged = "find role:listitem label:'Staged: staged.txt, Added'";
    app.until(staged, |e| !e.is_null());
    app.tell("click role:tab label:Changes");
    app.tell("key tab down enter");
    says(&mut app, "1 line added, 1 removed");
    app.tell("key down enter");
    says(&mut app, "1 line added, 0 removed");
    // A file that is both staged and unstaged counts once.
    let button = |label: &str| format!("find role:button label:'{label}'");
    fs::write(plain.join("staged.txt"), "again").unwrap();
    app.until(
        "find role:listitem label:'Unstaged: staged.txt, Modified'",
        |e| !e.is_null(),
    );
    app.until(&button("plain, 2 changed files"), |e| !e.is_null());
    if let Ok(picture) = std::env::var("CHANGES_PICTURE") {
        app.tell(&format!("screenshot {picture}"));
    }
    // Away from the screen, a project keeps its last number.
    app.tell(&format!("key {KEY}-1"));
    app.until("find role:tree", |e| !e.is_null());
    // A reading that started on the screen still ends, and would find the new file.
    app.tell("wait 2000");
    fs::write(plain.join("new.txt"), "new").unwrap();
    app.tell("wait 1000");
    app.until(&button("plain, 2 changed files"), |e| !e.is_null());
    app.tell(&format!("key {KEY}-2"));
    app.until(&button("plain, 3 changed files"), |e| !e.is_null());
    // After the app opens, the number is there before the project comes to the screen.
    app.tell(&format!("key {KEY}-1"));
    app.tell("quit");
    app.child.wait().unwrap();
    let mut command = Command::new(APP);
    command.args([&plain, &other]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.until("find role:treeitem label:file.txt", |e| !e.is_null());
    // The one on the screen has no Git, and so no branch.
    assert_eq!(app.tell("find role:status")["count"], 0);
    app.until(&button("plain, 3 changed files"), |e| !e.is_null());
    app.tell("click role:button label:'plain, 3 changed files'");
    app.tell("click role:tab label:Changes");
    fs::write(plain.join(".git/HEAD"), "ref: refs/heads/.invalid\n").unwrap();
    says(&mut app, "The Git repository could not be read.");
    app.until(&button("plain"), |e| !e.is_null());
}

#[test]
fn a_change_opens_its_diff() {
    let dir = TempDir::new("diff");
    let home = TempDir::new("diff-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let write = |first: &str, last: &str| {
        let same = |from: u8| -> String {
            (from..from + 30)
                .map(|n| format!("const LINE_{n}: u8 = {n}; // the same\n"))
                .collect()
        };
        let text = format!("{}{first}\n{}{last}\n", same(10), same(50));
        fs::write(repo.join("main.rs"), text).unwrap();
    };
    write("fn first() {}", "fn last() {}");
    fs::write(repo.join("run.sh"), "echo\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    write("fn first() -> u8 {\n    1\n}", "fn last() {}");
    git(&repo, &["add", "main.rs"]);
    git(&repo, &["update-index", "--chmod=+x", "run.sh"]);
    write("fn first() -> u8 {\n    1\n}", "fn last(n: u8) {}");

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:tab label:Changes");
    let row = |label: &str| format!("find role:listitem label:'{label}'");
    app.until(&row("Unstaged: main.rs, Modified"), |e| !e.is_null());
    let before = snapshot(&dir.0);
    // Each group has its own tab.
    let group = "find role:group";
    app.double_click("role:listitem label:'Unstaged: main.rs, Modified'");
    app.until(group, |e| e["label"] == "1 line added, 1 removed");
    app.tell("click role:listitem label:'Staged: main.rs, Modified'");
    app.until(group, |e| e["label"] == "3 lines added, 1 removed");
    for name in ["main.rs (changes)", "main.rs (staged)"] {
        let tab = app.tell(&format!("find role:tab label:'{name}'"));
        assert_eq!(tab["count"], 1, "{tab}");
    }
    app.tell("wait 500");
    let picture = |app: &mut App, name: &str| {
        if let Ok(folder) = std::env::var("DIFF_PICTURES") {
            app.tell("wait 500");
            app.tell(&format!("screenshot {folder}/{name}.png"));
        }
    };
    picture(&mut app, "unified");
    // The unchanged lines are collapsed, and a button shows them.
    let folded = "find role:button label:'Expand 27 unchanged lines'";
    app.until(folded, |e| !e.is_null());
    assert_eq!(app.tell(folded)["count"], 1);
    app.tell("click role:tab label:'Side by side'");
    picture(&mut app, "side-by-side");
    app.tell("click role:button label:'Expand 27 unchanged lines'");
    app.until(folded, Value::is_null);
    // The other tab keeps its own format, and the keyboard goes with the person.
    app.tell(&format!("key {KEY}-w"));
    app.until(group, |e| e["label"] == "1 line added, 1 removed");
    let format = |app: &mut App, name: &str| {
        app.tell(&format!("find role:tab label:'{name}'"))["elements"][0]["selected"].clone()
    };
    assert_eq!(format(&mut app, "Unified"), true);

    // Only the permission is another.
    app.tell("click role:listitem label:'Staged: run.sh, Modified'");
    app.until(group, |e| {
        e["label"] == "Mode changed from 100644 (file) to 100755 (executable file)."
    });
    picture(&mut app, "mode");
    app.tell("click role:button label:'View file'");
    app.until("find role:multilinetextinput", |e| {
        e["value"] == "echo\n" && e["focused"] == true
    });
    app.until(group, Value::is_null);
    assert_eq!(before, snapshot(&dir.0));

    // Only the files come back with the app.
    app.tell("quit");
    app.child.wait().unwrap();
    let mut command = Command::new(APP);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.until("find role:multilinetextinput", |e| e["value"] == "echo\n");
    let tabs = app.tell("find role:tab label:'main.rs (changes)'");
    assert_eq!(tabs["count"], 0);
}

#[test]
fn a_changed_file_leads_to_its_diff() {
    let dir = TempDir::new("marks");
    let home = TempDir::new("marks-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let lines = |skip: usize| -> String {
        let all = (1..20).filter(|n| *n != skip);
        all.map(|n| format!("let line_{n} = {n};\n")).collect()
    };
    fs::write(repo.join("main.rs"), lines(0)).unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    fs::write(repo.join("new.rs"), "").unwrap();

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:treeitem label:main.rs");
    let editor = "find role:multilinetextinput";
    app.until(editor, |e| !e.is_null());
    let button = "find role:button label:'View changes'";
    assert_eq!(app.tell(button)["count"], 0);
    // The file changes while it is open: one line goes away, one is another and two are new.
    let changed = lines(6).replace("line_3 ", "third ") + "// new\n// new\n";
    fs::write(repo.join("main.rs"), &changed).unwrap();
    app.until(button, |e| !e.is_null());
    app.until(editor, |e| e["value"] == changed.as_str());
    if let Ok(folder) = std::env::var("DIFF_PICTURES") {
        app.tell("wait 1000");
        app.tell(&format!("screenshot {folder}/marks.png"));
    }
    app.tell("click role:button label:'View changes'");
    app.until("find role:group", |e| {
        e["label"] == "3 lines added, 2 removed"
    });
    // Git does not know this one.
    app.tell("click role:treeitem label:new.rs");
    app.until(editor, |e| e["value"] == "");
    assert_eq!(app.tell(button)["count"], 0);
    // There is nothing left to compare with the index.
    app.tell("click role:treeitem label:main.rs");
    app.until(button, |e| !e.is_null());
    git(&repo, &["add", "main.rs"]);
    app.until(button, Value::is_null);
}

#[test]
fn an_open_diff_follows_the_disk() {
    let dir = TempDir::new("follow");
    let home = TempDir::new("follow-home");
    let (repo, tree) = (dir.0.join("repo"), dir.0.join("tree"));
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    // The changes are far from each other, and each one is taller than the window.
    let text = |first: &str, last: &str| -> String {
        let same = |name: &str| -> String { (0..60).map(|n| format!("{name} {n}\n")).collect() };
        let (a, b, c) = (same("a"), same("b"), same("c"));
        format!("{a}{first}{b}{last}{c}")
    };
    let file = tree.join("main.txt");
    fs::write(repo.join("main.txt"), text("", "")).unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    // The repository of the project is outside it.
    let name = tree.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "other", name]);
    let (first, last) = ("first\n".repeat(100), "last\n".repeat(100));
    fs::write(&file, text(&first, &last)).unwrap();

    let mut command = Command::new(APP);
    command.arg(&tree);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:tab label:Changes");
    let row = "listitem label:'Unstaged: main.txt, Modified'";
    app.until(&format!("find role:{row}"), |e| !e.is_null());
    app.tell(&format!("click role:{row}"));
    let says = |app: &mut App, label: &str| {
        app.until("find role:group", |e| e["label"] == label);
    };
    says(&mut app, "200 lines added, 0 removed");
    app.tell("wait 500");
    let folds = |app: &mut App| -> Vec<String> {
        app.tell("wait 500");
        let found = app.tell("find role:button");
        (found["elements"].as_array().unwrap().iter())
            .filter_map(|e| e["label"].as_str().filter(|l| l.starts_with("Expand ")))
            .map(String::from)
            .collect()
    };
    // At the start it stays there, with the button of the first lines on the screen.
    let start = ["Expand 57 unchanged lines"];
    assert_eq!(folds(&mut app), start);
    fs::write(&file, text(&first, &format!("{last}more\n"))).unwrap();
    says(&mut app, "201 lines added, 0 removed");
    assert_eq!(folds(&mut app), start);
    // In the middle of the second change there is no button.
    app.tell("key f7");
    app.tell("key f7");
    assert_eq!(folds(&mut app), Vec::<String>::new());
    fs::write(&file, text(&first, &last)).unwrap();
    says(&mut app, "200 lines added, 0 removed");
    assert_eq!(folds(&mut app), Vec::<String>::new());

    // Only Git changes something, outside the project.
    app.tell("click role:tab label:'main.txt (changes)'");
    git(&tree, &["add", "main.txt"]);
    app.until("find role:tab label:Unified", Value::is_null);
    let staged = "listitem label:'Staged: main.txt, Modified'";
    app.until(&format!("find role:{staged}"), |e| !e.is_null());
    // The keyboard was in the lines, and shortcuts still work.
    app.tell(&format!("key {KEY}-w"));
    app.until("find role:tab label:'main.txt (changes)'", Value::is_null);
    app.tell(&format!("click role:{staged}"));
    says(&mut app, "200 lines added, 0 removed");
    git(&tree, &["commit", "-q", "-m", "second"]);
    app.until("find role:tab label:Unified", Value::is_null);
    app.tell(&format!("key {KEY}-w"));

    // A file in conflict has no two versions to compare.
    fs::write(&file, text("mine\n", "")).unwrap();
    app.until(&format!("find role:{row}"), |e| !e.is_null());
    app.tell(&format!("click role:{row}"));
    app.until("find role:tab label:Unified", |e| !e.is_null());
    fs::write(&file, text("theirs\n", "")).unwrap();
    git(&tree, &["commit", "-q", "-a", "-m", "theirs"]);
    git(&tree, &["switch", "-q", "-c", "mine", "HEAD~"]);
    fs::write(&file, text("mine\n", "")).unwrap();
    git(&tree, &["commit", "-q", "-a", "-m", "mine"]);
    let mut merge = Command::new("git");
    merge.args(["-c", "user.name=t", "-c", "user.email=t@t", "merge"]);
    let merge = merge.arg("other").current_dir(&tree).output().unwrap();
    assert_eq!(merge.status.code(), Some(1), "the merge has a conflict");
    app.until("find role:tab label:Unified", Value::is_null);
    if let Ok(folder) = std::env::var("DIFF_PICTURES") {
        app.tell("wait 500");
        app.tell(&format!("screenshot {folder}/in-conflict.png"));
    }
    app.tell("click role:button label:'View file'");
    app.until("find role:multilinetextinput", |e| {
        e["value"].as_str().is_some_and(|t| t.contains("<<<<<<<"))
    });
}

#[test]
fn a_diff_may_ignore_spaces() {
    let dir = TempDir::new("spaces");
    let home = TempDir::new("spaces-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let write = |name: &str, text: &str| fs::write(repo.join(name), text).unwrap();
    let many = "line\n".repeat(3_000);
    write("both.rs", "fn a() {\nf(a, b);\n}\nlet x = 1;\n");
    write("many.txt", &many);
    write("only.txt", "a b\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    write("only.txt", "a  b\n");
    git(&repo, &["commit", "-q", "-a", "-m", "second"]);
    write("both.rs", "fn a() {\n    f(a,b);\n}\nlet x = 2;\n");
    write("many.txt", &many.replace("line", "  line"));

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1200 700");
    app.tell("click role:tab label:Changes");
    let before = snapshot(&dir.0);
    let picture = |app: &mut App, name: &str| {
        if let Ok(folder) = std::env::var("DIFF_PICTURES") {
            app.tell("wait 500");
            app.tell(&format!("screenshot {folder}/{name}.png"));
        }
    };
    let says = |app: &mut App, label: &str| {
        app.until(&format!("find role:group label:'{label}'"), |e| {
            !e.is_null()
        });
    };
    let (both, many) = (
        "role:listitem label:'Unstaged: both.rs, Modified'",
        "role:listitem label:'Unstaged: many.txt, Modified'",
    );
    let toggle = "click role:button label:'Ignore spaces'";
    let show = "find role:button label:'Show these lines'";
    let agree = "find role:button label:'Show diff'";
    // It starts off.
    app.until(&format!("find {both}"), |e| !e.is_null());
    app.double_click(both);
    says(&mut app, "2 lines added, 2 removed");
    picture(&mut app, "spaces-off");
    app.tell(toggle);
    says(&mut app, "1 line added, 1 removed");
    picture(&mut app, "spaces-on");
    app.tell("resize 1000 700");
    picture(&mut app, "spaces-narrow");
    app.tell("resize 1200 700");
    // Find looks only in the lines that show, with the text of the new version.
    app.tell(&format!("key {KEY}-f"));
    app.tell("type 'f(a'");
    app.until("find role:label", |e| e["value"] == "1/1");
    app.tell("key escape");

    // The other diffs follow. One without lines says why.
    app.tell(&format!("click {many}"));
    app.until(show, |e| !e.is_null());
    picture(&mut app, "spaces-only");
    // Now there are more lines than the limit, and nobody agreed to them.
    app.tell("click role:button label:'Show these lines'");
    app.until(agree, |e| !e.is_null());
    app.tell(toggle);
    app.until(show, |e| !e.is_null());
    app.tell(toggle);
    app.until(agree, |e| !e.is_null());
    app.tell("click role:button label:'Show diff'");
    says(&mut app, "3,000 lines added, 3,000 removed");
    // The tab does not ask again.
    app.tell(toggle);
    app.until(show, |e| !e.is_null());
    app.tell(toggle);
    says(&mut app, "3,000 lines added, 3,000 removed");
    // The one of before was compared without spaces.
    app.tell("click role:tab label:'both.rs (changes)'");
    says(&mut app, "2 lines added, 2 removed");

    // A commit does not change, but what shows of it does. The keyboard is enough.
    app.tell("click role:tab label:History");
    app.until("find role:listitem", |e| !e.is_null());
    app.tell("click role:listitem nth=0");
    let file = "role:listitem label:'only.txt, Modified'";
    app.until(&format!("find {file}"), |e| !e.is_null());
    app.double_click(file);
    says(&mut app, "1 line added, 1 removed");
    app.tell(toggle);
    app.until(show, |e| !e.is_null());
    // The tabs and the buttons above come first.
    for _ in 0..20 {
        app.tell("key tab");
        if app.tell(show)["elements"][0]["focused"] == true {
            break;
        }
    }
    app.until(show, |e| e["focused"] == true);
    app.tell("key enter");
    says(&mut app, "1 line added, 1 removed");
    assert_eq!(before, snapshot(&dir.0));
}

#[test]
fn a_diff_that_is_large_or_not_text_says_so() {
    let dir = TempDir::new("large-diff");
    let home = TempDir::new("large-diff-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    fs::write(repo.join("a.bin"), [0; 1234]).unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    fs::write(repo.join("a.bin"), [0; 1]).unwrap();
    fs::write(repo.join("many.txt"), "line\n".repeat(5_001)).unwrap();

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:tab label:Changes");
    let row = "listitem label:'Unstaged: many.txt, Untracked'";
    app.until(&format!("find role:{row}"), |e| !e.is_null());
    let picture = |app: &mut App, name: &str| {
        if let Ok(folder) = std::env::var("DIFF_PICTURES") {
            app.tell("wait 500");
            app.tell(&format!("screenshot {folder}/{name}.png"));
        }
    };
    app.tell("click role:listitem label:'Unstaged: a.bin, Modified'");
    app.until("find role:group", |e| {
        e["label"] == "It is a binary file, or was one. Old size: 1,234 bytes. New size: 1 byte."
    });
    picture(&mut app, "not-text");

    let button = "find role:button label:'Show diff'";
    app.tell(&format!("click role:{row}"));
    app.until(button, |e| !e.is_null());
    picture(&mut app, "large");
    app.tell("click role:button label:'Show diff'");
    app.until("find role:group", |e| {
        e["label"] == "5,001 lines added, 0 removed"
    });
    app.until(button, Value::is_null);
    // The tab does not ask again.
    app.tell(&format!("click role:{row}"));
    app.tell("wait 1000");
    assert_eq!(app.tell(button)["count"], 0);
}

#[test]
fn the_keyboard_goes_from_change_to_change() {
    let dir = TempDir::new("next");
    let home = TempDir::new("next-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    // The second change is taller than the window, and the last one is at the end.
    let write = |new: &str| {
        let same = |name: &str, count: usize| -> String {
            (0..count).map(|n| format!("{name} {n}\n")).collect()
        };
        let (a, b, c) = (same("a", 30), same("b", 40), same("c", 50));
        let text = format!("{a}{}{b}{}{c}{new}", new.repeat(5), new.repeat(150));
        fs::write(repo.join("main.txt"), text).unwrap();
    };
    write("");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    write("new\n");

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("click role:tab label:Changes");
    app.until("find role:listitem", |e| !e.is_null());
    app.tell("click role:listitem label:'Unstaged: main.txt, Modified'");
    app.until("find role:group", |e| {
        e["label"] == "156 lines added, 0 removed"
    });
    app.tell("wait 500");
    // Each place shows another button of unchanged lines, or none.
    let (first, second, last) = (Some(34), None, Some(44));
    let shows = |app: &mut App, lines: Option<u8>| {
        app.tell("wait 300");
        let found = app.tell("find role:button");
        let folded: Vec<_> = (found["elements"].as_array().unwrap().iter())
            .filter_map(|e| e["label"].as_str().filter(|l| l.starts_with("Expand ")))
            .collect();
        let expected = lines.map(|n| format!("Expand {n} unchanged lines"));
        assert_eq!(folded, Vec::from_iter(expected));
    };
    app.tell("key shift-f7");
    shows(&mut app, last);
    for place in [first, second, last, first] {
        app.tell("key f7");
        shows(&mut app, place);
    }
    for place in [last, second, first] {
        app.tell("key shift-f7");
        shows(&mut app, place);
    }
    // In a file the keys do nothing.
    app.tell("click role:button label:'View file'");
    app.until("find role:multilinetextinput", |e| e["focused"] == true);
    app.tell("key f7");
    app.tell("key ctrl-shift-tab");
    shows(&mut app, first);
    // Going back returns to each place that the person left in the diff (N2).
    app.tell("key f7 ctrl-tab ctrl-tab f7");
    shows(&mut app, last);
    app.tell("key ctrl-tab");
    for place in [last, second] {
        let editor = "find role:multilinetextinput";
        app.until(editor, |e| !e.is_null());
        app.tell(&format!("key {BACK}"));
        shows(&mut app, place);
        app.tell(&format!("key {BACK}"));
    }
    // A closed diff does not come back.
    app.tell("click role:tab label:'main.txt (changes)'");
    app.tell(&format!("key {KEY}-w"));
    app.tell(&format!("key {BACK} {BACK} {BACK}"));
    app.tell("wait 300");
    assert_eq!(
        app.tell("find role:tab label:'main.txt (changes)'")["count"],
        0
    );
}

#[test]
fn a_file_in_conflict_opens_as_text() {
    let dir = TempDir::new("conflict");
    let home = TempDir::new("conflict-home");
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    let write = |minutes: &str| {
        let code = format!("fn main() {{\n    let minutes = {minutes};\n}}\n");
        fs::write(repo.join("main.rs"), code).unwrap();
        let text = format!("Title\n=======\n\nIt takes {minutes} minutes.\n");
        fs::write(repo.join("README.md"), text).unwrap();
        fs::write(repo.join("gone.txt"), minutes).unwrap();
        git(&repo, &["add", "."]);
    };
    write("10");
    git(&repo, &["commit", "-q", "-m", "first"]);
    git(&repo, &["switch", "-q", "-c", "other"]);
    write("50");
    git(&repo, &["rm", "-q", "-f", "gone.txt"]);
    git(&repo, &["commit", "-q", "-m", "other"]);
    git(&repo, &["switch", "-q", "main"]);
    write("25");
    git(&repo, &["commit", "-q", "-m", "main"]);

    let mut command = Command::new(APP);
    command.arg(&repo);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.double_click("role:treeitem label:README.md");
    // It shows as a document, which is not an editor.
    app.until("find role:tab label:Reading", |e| !e.is_null());
    let editor = "find role:multilinetextinput";
    assert_eq!(app.tell(editor)["count"], 0);
    assert_eq!(app.tell("find role:group")["count"], 0);
    let mut merge = Command::new("git");
    merge.args(["-c", "user.name=t", "-c", "user.email=t@t", "merge"]);
    let merge = merge.arg("other").current_dir(&repo).output().unwrap();
    assert_eq!(merge.status.code(), Some(1), "the merge has a conflict");

    // The open document becomes its source, with the notice.
    let says = |app: &mut App, start: &str| {
        app.until("find role:group", |e| {
            e["label"].as_str().is_some_and(|l| l.starts_with(start))
        });
    };
    let marked = "In conflict. The marked lines";
    let has_marks = |e: &Value| {
        e["value"]
            .as_str()
            .is_some_and(|v| v.contains("<<<<<<< HEAD"))
    };
    app.until(editor, has_marks);
    says(&mut app, marked);
    app.tell("click role:tab label:Changes");
    app.until("find role:listitem", |e| {
        e["label"] == "In conflict: README.md, In conflict"
    });
    app.tell("click role:listitem label:'In conflict: gone.txt, In conflict'");
    app.until(editor, |e| e["value"] == "25");
    says(&mut app, "In conflict, but nothing in the file");
    app.tell("click role:listitem label:'In conflict: main.rs, In conflict'");
    app.until(editor, |e| {
        has_marks(e) && !e["value"].as_str().unwrap().contains("Title")
    });
    says(&mut app, marked);
    if let Ok(picture) = std::env::var("CONFLICT_PICTURE") {
        app.tell("wait 500");
        app.tell(&format!("screenshot {picture}"));
    }

    // After it is resolved, the notice goes away and the document comes back.
    write("30");
    app.until(editor, |e| {
        e["value"].as_str().is_some_and(|v| v.contains("= 30;"))
    });
    app.until("find role:group", Value::is_null);
    app.tell("click role:tab label:README.md");
    app.until(editor, Value::is_null);
}

#[test]
fn go_to_file_reaches_every_project() {
    let dir = TempDir::new("go-to");
    let home = TempDir::new("go-to-home");
    let (one, two) = (dir.0.join("one"), dir.0.join("two"));
    for (folder, files) in [
        (&one, ["same.txt", "a.txt"]),
        (&two, ["same.txt", "gone.txt"]),
    ] {
        fs::create_dir(folder).unwrap();
        for file in files {
            fs::write(
                folder.join(file),
                folder.file_name().unwrap().as_encoded_bytes(),
            )
            .unwrap();
        }
    }
    let mut command = Command::new(APP);
    command.args([&one, &two]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 500");
    let open = format!("key {KEY}-p");
    let editor = "find role:multilinetextinput";
    let options = |app: &mut App, wanted: &[&str]| {
        let mut labels = vec![];
        for _ in 0..50 {
            let found = app.tell("find role:listboxoption");
            let found = found["elements"].as_array().unwrap().iter();
            labels = found
                .map(|e| e["label"].as_str().unwrap().to_string())
                // The names of the projects, above their files.
                .filter(|label| !["one", "two"].contains(&&**label))
                .collect();
            if labels == wanted {
                return;
            }
            app.tell("wait 100");
        }
        panic!("{labels:?} instead of {wanted:?}");
    };
    // The project on the screen comes first. The other one was never on it.
    app.until("find role:treeitem label:gone.txt", |e| !e.is_null());
    app.tell(&open);
    options(&mut app, &["gone.txt", "same.txt", "a.txt", "same.txt"]);
    // The first result is chosen, also when the text before found something only in the other project.
    app.tell("type a.t");
    options(&mut app, &["a.txt"]);
    app.tell("key backspace backspace");
    options(&mut app, &["same.txt", "a.txt", "same.txt"]);
    app.tell("key enter");
    app.until(editor, |e| e["value"] == "two" && e["focused"] == true);
    // The keyboard goes to the file of the other project, and comes back to where it was in this one.
    app.tell("click role:treeitem label:gone.txt");
    app.until("find role:tab label:gone.txt", |e| !e.is_null());
    app.tell(&open);
    app.tell("type same");
    options(&mut app, &["same.txt", "same.txt"]);
    app.tell("key down enter");
    app.until(editor, |e| e["value"] == "one" && e["focused"] == true);
    app.tell(&format!("key {KEY}-2"));
    app.until(editor, |e| e["value"] == "two" && e["focused"] == false);
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    app.tell(&format!("key {KEY}-w"));
    app.tell(&format!("key {KEY}-1"));
    app.until(editor, |e| e["value"] == "one");
    // This reads the list of the other project after it left the screen. The next times keep it.
    app.tell(&open);
    options(&mut app, &["a.txt", "same.txt", "gone.txt", "same.txt"]);
    app.tell("wait 500");
    // A click while the list goes away does not leave the window without the keyboard.
    app.tell("key enter");
    app.tell("click role:treeitem label:same.txt");
    app.tell("wait 1000");
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    app.tell(&open);
    options(&mut app, &["a.txt", "same.txt", "gone.txt", "same.txt"]);
    app.tell("key escape");
    fs::rename(two.join("gone.txt"), two.join("new.txt")).unwrap();
    fs::write(one.join("b.txt"), "").unwrap();
    app.tell(&open);
    options(
        &mut app,
        &["a.txt", "b.txt", "same.txt", "gone.txt", "same.txt"],
    );
    // A file that went away says so, and its project reads the list again.
    app.tell("type gone");
    options(&mut app, &["gone.txt"]);
    app.tell("key enter");
    app.until("find role:treeitem label:new.txt", |e| !e.is_null());
    app.until(editor, Value::is_null);
    app.tell(&open);
    options(
        &mut app,
        &["new.txt", "same.txt", "a.txt", "b.txt", "same.txt"],
    );
    app.tell("key escape");
    // A project that cannot be read says so, and the others go on.
    app.tell(&format!("key {KEY}-1"));
    app.until("find role:treeitem label:b.txt", |e| !e.is_null());
    app.tell(&format!("key {KEY}-2"));
    app.tell("wait 500");
    fs::remove_dir_all(&one).unwrap();
    app.tell(&open);
    options(&mut app, &["new.txt", "same.txt", "It does not exist."]);
    app.tell("key up enter");
    app.until(editor, |e| e["value"] == "two" && e["focused"] == true);
}

#[test]
fn the_next_time_starts_where_it_stopped() {
    let dir = TempDir::new("resume");
    let home = TempDir::new("resume-home");
    let folder = |name: &str| dir.0.join(name);
    for (project, files) in [
        ("one", &["a.txt", "b.txt", "c.txt"][..]),
        ("two", &["d.txt"]),
        ("gone", &["e.txt"]),
    ] {
        fs::create_dir(folder(project)).unwrap();
        for file in files {
            fs::write(folder(project).join(file), file).unwrap();
        }
    }
    let start = |folders: &[&str]| {
        let mut command = Command::new(APP);
        command.args(folders.iter().map(|f| folder(f)));
        set_home(&mut command, &home.0);
        let mut app = App::start(command);
        app.tell("wait 500");
        app.tell("resize 1000 500");
        app
    };
    let quit = |mut app: App| {
        app.tell("quit");
        assert!(app.child.wait().unwrap().success());
    };
    let labels = |app: &mut App, role: &str| -> Vec<String> {
        let found = app.tell(&format!("find role:{role}"));
        let found = found["elements"].as_array().unwrap().iter();
        found.map(|e| e["label"].as_str().unwrap().into()).collect()
    };
    let editor = "find role:multilinetextinput";
    let button = |label: &str| format!("find role:button label:'{label}'");
    let file = |name: &str| format!("find role:treeitem label:{name}");
    let tab = |name: &str| format!("find role:tab label:{name}");
    let open = |app: &mut App, name: &str| {
        app.until(&file(name), |e| !e.is_null());
        app.tell(&format!("click role:treeitem label:{name}"));
        app.until(editor, |e| e["value"] == name);
    };

    let mut app = start(&["one", "two", "gone"]);
    open(&mut app, "e.txt");
    app.tell(&format!("key {KEY}-1"));
    for name in ["a.txt", "b.txt", "c.txt"] {
        open(&mut app, name);
        app.double_click(&format!("role:tab label:{name}"));
    }
    app.tell("click role:tab label:b.txt");
    app.until(editor, |e| e["value"] == "b.txt");
    app.tell(&format!("key {KEY}-2"));
    open(&mut app, "d.txt");
    quit(app);

    // One folder and one file are not there now. The others come back with nothing in the command.
    fs::rename(folder("gone"), folder("away")).unwrap();
    fs::remove_file(folder("one").join("a.txt")).unwrap();
    let mut app = start(&[]);
    app.until(editor, |e| e["value"] == "d.txt");
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    app.tell(&format!("key {KEY}-1"));
    app.until(editor, |e| e["value"] == "b.txt");
    assert_eq!(
        labels(&mut app, "tab"),
        [
            "Files", "Changes", "Search", "History", "a.txt", "b.txt", "c.txt"
        ]
    );
    app.tell("click role:tab label:c.txt");
    app.until(editor, |e| e["value"] == "c.txt");
    app.tell("click role:tab label:a.txt");
    app.until(editor, Value::is_null);
    // A tab that was never on the screen follows the disk too.
    fs::write(folder("one").join("a.txt"), "new").unwrap();
    app.until(editor, |e| e["value"] == "new");

    // The missing one keeps its place and its tabs, and opens when its folder is back.
    app.until(&button("gone, unavailable"), |e| !e.is_null());
    app.tell(&format!("key {KEY}-3"));
    app.until(&button("Try again"), |e| !e.is_null());
    if let Some(picture) = std::env::var_os("MISSING_PICTURE") {
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("click role:button label:'Try again'");
    app.tell("wait 300");
    quit(app);
    // The files opened with one click are still in temporary tabs, also after coming back.
    let session = settings_file(&home.0).with_file_name("session.txt");
    let session = fs::read_to_string(session).unwrap();
    let temporary = session.lines().filter(|l| l.starts_with("temporary"));
    let expected = ["temporary = d.txt", "temporary = e.txt"];
    assert_eq!(temporary.collect::<Vec<_>>(), expected);
    let mut app = start(&[]);
    app.until(&button("Try again"), |e| !e.is_null());
    // The keyboard reaches the button from where it is.
    fs::rename(folder("away"), folder("gone")).unwrap();
    app.tell("key tab enter");
    app.until(editor, |e| e["value"] == "e.txt");
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    assert_eq!(app.tell(&button("gone, unavailable"))["count"], 0);

    // A closed project is a recent one, also the next time.
    app.close_project();
    app.until(&button("gone"), Value::is_null);
    quit(app);
    let mut app = start(&["one"]);
    app.until(&tab("c.txt"), |e| !e.is_null());
    app.tell(&format!("key {KEY}-o"));
    app.until("find role:listboxoption label:gone", |e| !e.is_null());
    if let Some(picture) = std::env::var_os("RECENT_PICTURE") {
        app.tell("wait 500");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    assert_eq!(
        labels(&mut app, "listboxoption"),
        ["Choose a folder…", "gone"]
    );
    app.tell("type gon");
    app.tell("wait 200");
    assert_eq!(labels(&mut app, "listboxoption"), ["gone"]);
    app.tell("key enter");
    app.until(&file("e.txt"), |e| !e.is_null());
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    // Without any project, the first screen has them, the last one closed first.
    for _ in 0..3 {
        app.close_project();
    }
    app.until(&button("two"), |e| !e.is_null());
    if let Some(picture) = std::env::var_os("WELCOME_PICTURE") {
        app.tell("wait 500");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    fs::remove_dir_all(folder("two")).unwrap();
    app.tell("click role:button label:two");
    app.until(&button("Remove from sidebar"), |e| !e.is_null());
    app.tell("click role:button label:'Remove from sidebar'");
    app.until(&button("one"), |e| !e.is_null());
    app.tell("click role:button label:one");
    app.until(&file("b.txt"), |e| !e.is_null());
    quit(app);
    let mut app = start(&[]);
    app.until(&file("b.txt"), |e| !e.is_null());
    assert_eq!(app.tell(&button("one"))["count"], 1);
}
