//! Uses several tabs in the real window (docs/spec.md, P2 and C9).
//!
//! `cargo test --features driver --test tabs`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, build, snapshot};
use driver::{APP, App, BACK, FORWARD, KEY, set_home};
use serde_json::Value;
use std::fs;
use std::process::Command;

/// The names of the open files, without the tabs of the side panel.
fn names(app: &mut App) -> Vec<String> {
    let tabs = app.tell("find role:tab");
    let label = |e: &Value| e["label"].as_str().unwrap().to_string();
    let all = tabs["elements"].as_array().unwrap().iter().map(label);
    all.filter(|l| !["Files", "Changes", "Search", "History"].contains(&l.as_str()))
        .collect()
}

#[test]
fn each_tab_keeps_its_place() {
    let dir = TempDir::new("tabs");
    let home = TempDir::new("tabs-home");
    let (project, other) = (dir.0.join("project"), dir.0.join("other"));
    for folder in [&project.join("a"), &project.join("b"), &other] {
        fs::create_dir_all(folder).unwrap();
    }
    for file in ["a/mod.txt", "b/mod.txt", "one.txt", "two.txt"] {
        fs::write(project.join(file), file).unwrap();
    }
    fs::write(project.join("binary"), [0; 4]).unwrap();
    let lines = "const A: u8 = 1;\n".repeat(300);
    let long = format!("{lines}fn f() {{\n    1;\n}}\n{lines}struct Result;\n");
    fs::write(project.join("long.rs"), &long).unwrap();

    let mut command = Command::new(APP);
    command.args([&other, &project]);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 500");
    let key = KEY;
    let editor = "find role:multilinetextinput";
    let is = |text: &'static str| move |e: &Value| e["value"] == text;
    let is_long = |e: &Value| e["value"] == long.as_str();

    // One click shows a file in a temporary tab, which the next one takes. The keyboard stays in the tree,
    // where Enter on the same file keeps the tab.
    app.until("find role:treeitem label:one.txt", |e| !e.is_null());
    app.tell("click role:treeitem label:one.txt");
    app.until(editor, is("one.txt"));
    app.tell("click role:treeitem label:long.rs");
    app.until(editor, is_long);
    assert_eq!(names(&mut app), ["long.rs"]);
    app.tell("key enter");
    // Two clicks keep it too, in the tree or in the tab.
    for _ in 0..2 {
        app.tell("click role:treeitem label:one.txt");
    }
    app.tell("click role:treeitem label:two.txt");
    app.until(editor, is("two.txt"));
    assert_eq!(names(&mut app), ["long.rs", "one.txt", "two.txt"]);
    for _ in 0..2 {
        app.tell("click role:tab label:two.txt");
    }
    app.tell("click role:treeitem label:binary");
    app.until(editor, Value::is_null);
    assert_eq!(names(&mut app).len(), 4);
    app.tell(&format!("key {key}-w"));
    app.until(editor, is("two.txt"));
    // A file that is already open keeps its only tab.
    app.tell("click role:treeitem label:one.txt");
    app.until(editor, is("one.txt"));
    assert_eq!(names(&mut app), ["long.rs", "one.txt", "two.txt"]);
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    // Two files with the same name also show their folders.
    for path in ["a/mod", "b/mod"] {
        app.tell(&format!("key {key}-p"));
        app.tell("wait 500");
        app.tell(&format!("type '{path}'"));
        app.tell("wait 200");
        app.tell("key enter");
        app.until(editor, |e| {
            e["value"] == format!("{path}.txt") && e["focused"] == true
        });
    }
    let all = [
        "long.rs",
        "one.txt",
        "two.txt",
        "mod.txt (a)",
        "mod.txt (b)",
    ];
    assert_eq!(names(&mut app), all);

    // After the last tab comes the first. The line of the cursor shows its fold button.
    app.tell("key ctrl-tab");
    app.until(editor, |e| is_long(e) && e["focused"] == true);
    app.tell(&format!("key {key}-shift-f"));
    app.tell("type 'fn f'");
    app.until("find role:listitem", |e| {
        e["label"] == "long.rs:301 fn f() {"
    });
    app.tell("key tab tab tab tab down enter");
    app.tell("wait 500");
    app.tell("click role:tab label:Files");
    let fold = "find role:button label:Fold";
    let top = |e: &Value| e["bounds"]["y"].as_f64();
    let line = app.until(fold, |e| !e.is_null());
    app.tell("key ctrl-shift-tab");
    app.until(editor, |e| is("b/mod.txt")(e) && e["focused"] == true);
    // In another tab the text gets larger, and the file changes after that line.
    app.tell("click role:button label:A+");
    let longer = format!("{long}// changed\n");
    fs::write(project.join("long.rs"), &longer).unwrap();
    fs::remove_file(project.join("one.txt")).unwrap();
    app.until("find role:treeitem label:one.txt", Value::is_null);
    app.tell("wait 500");
    app.tell("click role:tab label:long.rs");
    let back = app.until(editor, |e| e["value"] == longer.as_str());
    assert_eq!(back["focused"], true);
    app.tell("wait 500");
    app.until(fold, |e| {
        !e.is_null() && (top(e).unwrap() - top(&line).unwrap()).abs() < 40.
    });
    // The deleted file keeps its tab and its last content.
    app.tell("key ctrl-tab");
    app.until(editor, is("one.txt"));

    // Another project has its own tabs.
    app.tell(&format!("key {key}-1"));
    app.until(editor, Value::is_null);
    assert!(names(&mut app).is_empty());
    app.tell(&format!("key {key}-2"));
    app.until(editor, |e| is("one.txt")(e) && e["focused"] == true);
    assert_eq!(names(&mut app), all);

    // Closing shows the next tab, or the previous one after the last, and the keyboard stays in the file.
    app.tell(&format!("key {key}-w"));
    app.until(editor, |e| is("two.txt")(e) && e["focused"] == true);
    app.tell("key ctrl-tab ctrl-tab");
    app.until(editor, is("b/mod.txt"));
    app.tell(&format!("key {key}-w"));
    app.until(editor, |e| is("a/mod.txt")(e) && e["focused"] == true);
    assert_eq!(names(&mut app), ["long.rs", "two.txt", "mod.txt"]);
    // The button closes a tab that is not on the screen.
    app.tell("click role:button label:'Close long.rs'");
    app.tell("wait 200");
    assert_eq!(names(&mut app), ["two.txt", "mod.txt"]);
    app.until(editor, is("a/mod.txt"));
    // A file that did not open has the keyboard too, and gives it to the text when there is one.
    app.tell(&format!("key {key}-p"));
    app.tell("wait 500");
    app.tell("type binary");
    app.tell("wait 200");
    app.tell("key enter");
    app.until(editor, Value::is_null);
    fs::write(project.join("binary"), "text").unwrap();
    app.until(editor, |e| is("text")(e) && e["focused"] == true);
    app.tell(&format!("key {key}-w"));
    app.until(editor, is("a/mod.txt"));
    // Without tabs the shortcuts still work.
    app.tell(&format!("key {key}-w {key}-w {key}-w ctrl-tab"));
    app.until(editor, Value::is_null);
    assert!(names(&mut app).is_empty());
    // Going from result to result does not keep the tab. Enter again on the same one does.
    app.tell(&format!("key {key}-shift-f"));
    app.tell("type 'const A'");
    app.until("find role:listitem", |e| {
        e["label"] == "long.rs:1 const A: u8 = 1;"
    });
    app.tell("key tab tab tab tab down enter down enter");
    app.until(editor, |e| e["value"] == longer.as_str());
    app.tell("click role:tab label:Files");
    app.tell("click role:treeitem label:two.txt");
    app.until(editor, is("two.txt"));
    assert_eq!(names(&mut app), ["two.txt"]);
    app.tell("click role:tab label:Search");
    app.tell("click role:listitem label:'long.rs:1 const A: u8 = 1;'");
    app.tell("key enter");
    app.tell("click role:tab label:Files");
    app.tell("click role:treeitem label:two.txt");
    app.until(editor, is("two.txt"));
    assert_eq!(names(&mut app), ["long.rs", "two.txt"]);
    app.tell(&format!("key {key}-b"));
    app.until("find role:tree", Value::is_null);

    // A line after the name, or alone for the file on the screen (N1). What the person types shows the place
    // of the cursor.
    let go_to = |app: &mut App, text: &str| {
        app.tell(&format!("key {key}-p"));
        app.tell("wait 500");
        app.tell(&format!("type '{text}'"));
        app.tell("wait 200");
        app.tell("key enter");
        app.tell("wait 1000");
    };
    go_to(&mut app, "long.rs:301:4");
    app.tell(&format!("key {key}-e"));
    app.tell("wait 500");
    app.tell("type X");
    let once = longer.replace("fn f()", "fn Xf()");
    app.until(editor, |e| e["value"] == once.as_str());
    // The text that was not saved stays, and a line after the end goes to the end.
    for (line, start) in [(":2", "const A: u8 = 1;\nY"), (":9999", "")] {
        go_to(&mut app, line);
        app.tell("type Y");
        app.until(editor, |e| {
            let text = e["value"].as_str().unwrap_or("");
            text.contains("fn Xf()")
                && text.ends_with('Y') == start.is_empty()
                && text.starts_with(start)
        });
    }
}

#[test]
fn going_back_returns_to_the_same_place() {
    let dir = TempDir::new("back");
    let home = TempDir::new("back-home");
    let project = dir.0.join("project");
    fs::create_dir(&project).unwrap();
    let lines = "const A: u8 = 1;\n".repeat(300);
    let long = format!("{lines}fn f() {{\n    1;\n}}\n{lines}");
    let fill = "Text.\n\n".repeat(60);
    let doc = format!("# Doc\n\n[to-part](#part)\n\n{fill}## Part\n\n{fill}");
    let files = [
        ("long.rs", &*long),
        ("doc.md", &doc),
        ("gone.txt", "gone"),
        ("one.txt", "one"),
    ];
    for (name, text) in files {
        fs::write(project.join(name), text).unwrap();
    }
    let mut command = Command::new(APP);
    command.arg(&project);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 500");
    let editor = "find role:multilinetextinput";
    let go_to = |app: &mut App, text: &str| {
        app.tell(&format!("key {KEY}-p"));
        app.tell("wait 500");
        app.tell(&format!("type '{text}'"));
        app.tell("wait 200");
        app.tell("key enter");
        app.tell("wait 700");
    };
    let press = |app: &mut App, key: &str| {
        app.tell(&format!("key {key}"));
        app.tell("wait 500");
    };
    let is = |text: &'static str| move |e: &Value| e["value"] == text && e["focused"] == true;

    // With nowhere to go, nothing happens.
    press(&mut app, BACK);
    assert!(names(&mut app).is_empty());
    let (to_back, to_forward) = (
        "role:button label:'Go back'",
        "role:button label:'Go forward'",
    );
    let can = |app: &mut App, back: bool, forward: bool| {
        for (button, can) in [(to_back, back), (to_forward, forward)] {
            app.until(&format!("find {button}"), |e| {
                (e["disabled"] == true) != can
            });
        }
    };
    can(&mut app, false, false);
    // Only the line of the cursor shows its fold button, so it says where the cursor and the page are.
    let fold = "find role:button label:Fold";
    go_to(&mut app, "long.rs:301");
    let line = app.until(fold, |e| !e.is_null());
    let same = |e: &Value| e["bounds"]["y"] == line["bounds"]["y"];
    go_to(&mut app, ":2");
    app.until(fold, Value::is_null);
    press(&mut app, BACK);
    app.until(fold, same);
    press(&mut app, FORWARD);
    app.until(fold, Value::is_null);
    press(&mut app, BACK);
    app.until(fold, same);
    // The buttons do the same.
    can(&mut app, false, true);
    app.tell(&format!("click {to_forward}"));
    app.until(fold, Value::is_null);
    can(&mut app, true, false);
    app.tell(&format!("click {to_back}"));
    app.until(fold, same);
    // Another file, and then there is nothing forward.
    go_to(&mut app, "one.txt");
    app.until(editor, is("one"));
    can(&mut app, true, false);
    press(&mut app, FORWARD);
    app.until(editor, is("one"));
    press(&mut app, BACK);
    app.until(fold, same);
    assert_eq!(app.tell(editor)["elements"][0]["focused"], true);
    press(&mut app, FORWARD);
    app.until(editor, is("one"));
    // A closed file opens again, in the temporary tab.
    press(&mut app, &format!("{KEY}-w"));
    app.until(fold, same);
    press(&mut app, BACK);
    app.until(editor, is("one"));
    assert_eq!(names(&mut app), ["long.rs", "one.txt"]);
    app.tell("click role:treeitem label:gone.txt");
    app.until(editor, |e| e["value"] == "gone");
    assert_eq!(names(&mut app), ["long.rs", "gone.txt"]);
    // One that is not there anymore is skipped, and so is the place on the screen.
    press(&mut app, BACK);
    app.until(editor, is("one"));
    fs::remove_file(project.join("gone.txt")).unwrap();
    app.until("find role:treeitem label:gone.txt", Value::is_null);
    press(&mut app, FORWARD);
    app.until(editor, is("one"));
    assert_eq!(names(&mut app), ["long.rs", "one.txt"]);

    // A document keeps its page, and each view is a place of its own.
    let page = "find role:document";
    go_to(&mut app, "doc.md");
    app.until(page, |e| !e.is_null());
    app.tell("key pagedown pagedown");
    app.tell("wait 300");
    let left = app.tell(page)["elements"][0]["value"].clone();
    assert!(!left.as_str().unwrap().starts_with("0/"), "{left}");
    let now = |e: &Value| {
        e["value"]
            .as_str()
            .map(|v| v.split('/').next().unwrap().to_string())
    };
    let left = now(&app.tell(page)["elements"][0]);
    go_to(&mut app, "doc.md:3");
    app.until(editor, |e| e["value"] == doc.as_str());
    press(&mut app, BACK);
    app.until(page, |e| now(e) == left);
    press(&mut app, FORWARD);
    app.until(editor, |e| e["value"] == doc.as_str());
    press(&mut app, BACK);
    // After closing it, too.
    press(&mut app, &format!("{KEY}-w"));
    app.until(page, Value::is_null);
    press(&mut app, BACK);
    app.until(page, |e| now(e) == left);
    // And after a link to a section of the same document. The keyboard is already in it.
    app.tell("key home tab enter");
    app.tell("wait 1200");
    app.until(page, |e| {
        now(e).is_some_and(|n| n.parse::<f64>().unwrap() > 1_000.)
    });
    press(&mut app, BACK);
    app.until(page, |e| now(e).as_deref() == Some("0"));

    // The file has fewer lines now, and text that was not saved stays.
    go_to(&mut app, "long.rs:500");
    go_to(&mut app, "one.txt");
    app.tell(&format!("key {KEY}-e"));
    app.tell("wait 500");
    app.tell("type X");
    app.until(editor, is("Xone"));
    fs::write(project.join("long.rs"), "a\nb").unwrap();
    app.tell("wait 1000");
    press(&mut app, BACK);
    app.until(editor, is("a\nb"));
    app.tell(&format!("key {KEY}-e"));
    app.tell("wait 500");
    app.tell("type Y");
    app.until(editor, |e| {
        e["value"]
            .as_str()
            .is_some_and(|v| v.starts_with("a\n") && v.contains('Y'))
    });
    press(&mut app, FORWARD);
    app.until(editor, is("Xone"));
    assert_eq!(fs::read_to_string(project.join("one.txt")).unwrap(), "one");
}

/// N5.
#[test]
fn a_symbol_of_the_file_is_one_text_away() {
    let dir = TempDir::new("symbols");
    let home = TempDir::new("symbols-home");
    let project = dir.0.join("project");
    fs::create_dir(&project).unwrap();
    let fill = "Text.\n\n".repeat(80);
    let doc = format!("# Doc\n\n{fill}## Part\n\n{fill}## Part\n\n{fill}");
    let code = format!(
        "struct Tide;\n{}fn high_tide() {{}}\n",
        "const A: u8 = 1;\n".repeat(200)
    );
    for (name, text) in [("a.rs", &*code), ("doc.md", &doc), ("plain.txt", "x")] {
        fs::write(project.join(name), text).unwrap();
    }
    let mut command = Command::new(APP);
    command.arg(&project);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("resize 1000 500");
    app.until("find role:treeitem label:a.rs", |e| !e.is_null());
    let before = snapshot(&dir.0);
    let open = |app: &mut App, text: &str| {
        app.tell(&format!("key {KEY}-p"));
        app.tell("wait 500");
        app.tell(&format!("type '{text}'"));
    };
    let shows = |app: &mut App, label: &str| {
        app.until(&format!("find label:'{label}'"), |e| !e.is_null());
    };
    let line = |app: &mut App, expected: &str| {
        app.tell("wait 700");
        app.tell(&format!("key {KEY}-shift-l"));
        app.until("find role:status id:notice", |e| {
            e["label"].as_str().is_some_and(|l| l.ends_with(expected))
        });
    };
    // Without a file, and in one without symbols, there is nothing to choose.
    open(&mut app, "@");
    app.tell("key enter escape");
    open(&mut app, "a.rs");
    app.tell("wait 300");
    app.tell("key enter");
    line(&mut app, "a.rs:1");
    // All of them, in the order of the file.
    open(&mut app, "@");
    shows(&mut app, "Tide, type, 1");
    shows(&mut app, "high_tide, function, 202");
    if let Ok(picture) = std::env::var("SYMBOLS_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{picture}'"));
    }
    app.tell("wait 200");
    app.tell("key down enter");
    line(&mut app, "a.rs:202");
    app.tell(&format!("key {BACK}"));
    line(&mut app, "a.rs:1");
    // Every word, in any case. And the text goes back to being about files.
    open(&mut app, "@TIDE high");
    shows(&mut app, "high_tide, function, 202");
    app.until("find label:'Tide, type, 1'", Value::is_null);
    app.tell("key enter");
    line(&mut app, "a.rs:202");
    open(&mut app, "@tide");
    shows(&mut app, "Tide, type, 1");
    app.tell(&format!("key {KEY}-a"));
    app.tell("type 'doc.md'");
    app.tell("wait 300");
    app.tell("key enter");

    // In a document, the page goes to the heading, also to the second one with the same text.
    let page = "find role:document";
    let at = |e: &Value| {
        let value = e["value"].as_str()?;
        value.split('/').next()?.parse::<f64>().ok()
    };
    app.until(page, |e| at(e) == Some(0.));
    open(&mut app, "@part");
    app.tell("wait 500");
    app.tell("key enter");
    app.tell("wait 1200");
    let first = at(&app.until(page, |e| at(e).is_some_and(|y| y > 500.))).unwrap();
    open(&mut app, "@part");
    app.tell("wait 500");
    app.tell("key down enter");
    app.until(page, |e| at(e).is_some_and(|y| y > first + 500.));
    app.tell("click role:tab label:Source");
    open(&mut app, "@part");
    app.tell("wait 500");
    app.tell("key enter");
    line(&mut app, "doc.md:163");
    assert_eq!(before, snapshot(&dir.0));
}

#[test]
fn copying_the_path_gives_what_go_to_file_accepts() {
    let dir = TempDir::new("copy");
    let home = TempDir::new("copy-home");
    let project = build(&dir.0);
    let mut command = Command::new(APP);
    command.arg(&project);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 500");
    let (path, with_line) = (format!("{KEY}-shift-c"), format!("{KEY}-shift-l"));
    let notice = "find role:status id:notice";
    let copy = |app: &mut App, key: &str, said: &str| {
        app.tell(&format!("key {key}"));
        app.until(notice, |e| e["label"] == said);
    };
    let go_to = |app: &mut App, text: &str| {
        app.tell(&format!("key {KEY}-p"));
        app.tell("wait 500");
        app.tell(&format!("type '{text}'"));
        app.tell("wait 200");
        app.tell("key enter");
        app.tell("wait 700");
    };
    // Goes to what was copied, after checking it.
    let paste = |app: &mut App, copied: &str| {
        app.tell(&format!("key {KEY}-p"));
        app.tell("wait 500");
        app.tell(&format!("key {KEY}-v"));
        app.until("find role:textinput", |e| e["value"] == copied);
        app.tell("key enter");
        app.tell("wait 700");
    };

    // Without a file there is nothing to copy.
    app.tell(&format!("key {path} {with_line}"));
    app.tell("wait 200");
    app.until(notice, Value::is_null);
    // The cursor goes to the third line, and the selection still starts in the second one.
    go_to(&mut app, "src/main.rs:2");
    app.tell("key shift-down");
    copy(&mut app, &with_line, "Copied: src/main.rs:2");
    go_to(&mut app, ":1");
    paste(&mut app, "src/main.rs:2");
    copy(&mut app, &with_line, "Copied: src/main.rs:2");
    copy(&mut app, &path, "Copied: src/main.rs");
    // A click in the path does the same, and the keyboard stays in the text.
    copy(&mut app, &with_line, "Copied: src/main.rs:2");
    app.tell("click role:button label:src/main.rs");
    app.until(notice, |e| e["label"] == "Copied: src/main.rs");
    copy(&mut app, &with_line, "Copied: src/main.rs:2");
    // A diff and a document have no line.
    app.tell("click role:button label:'View changes'");
    app.until("find role:multilinetextinput", Value::is_null);
    copy(&mut app, &with_line, "Copied: src/main.rs");
    go_to(&mut app, "README.md");
    app.until("find role:document", |e| !e.is_null());
    copy(&mut app, &with_line, "Copied: README.md");
    // A name with a line break leaves the clipboard as it was.
    if cfg!(unix) {
        go_to(&mut app, "touch pasted");
        app.until("find role:multilinetextinput", |e| {
            e["value"] == "a name with two lines\n"
        });
        for key in [&path, &with_line] {
            let said = "The path was not copied. It has a line break or another control character.";
            copy(&mut app, key, said);
        }
        paste(&mut app, "README.md");
        app.until("find role:document", |e| !e.is_null());
    }
    // The footer says it only for a while.
    app.tell("wait 5500");
    app.until(notice, Value::is_null);
}

#[test]
fn without_a_file_the_screen_says_what_to_do() {
    let dir = TempDir::new("no-file");
    let home = TempDir::new("no-file-home");
    let project = build(&dir.0);
    let mut command = Command::new(APP);
    command.arg(&project);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 500");
    let field = "find role:textinput";
    let picture = |app: &mut App, name: &str| {
        if let Ok(folder) = std::env::var("TABS_PICTURES") {
            app.tell("wait 300");
            app.tell(&format!("screenshot {folder}/{name}.png"));
        }
    };
    picture(&mut app, "no-file");
    let side = "find role:button label:'Show side panel'";
    app.until(side, Value::is_null);
    // The other one is in the top bar.
    app.tell("click role:button label:'Go to file' nth=1");
    app.until(field, |e| e["focused"] == true);
    app.tell("key escape");
    app.until(field, Value::is_null);
    app.tell(&format!("key {KEY}-b"));
    app.until("find role:tree", Value::is_null);
    app.until(side, |e| !e.is_null());
    picture(&mut app, "no-file-no-side");
    // From the keyboard, and the shortcuts still work after the button goes away.
    app.tell("key tab tab tab enter");
    app.until("find role:tree", |e| !e.is_null());
    app.until(side, Value::is_null);
    app.tell(&format!("key {KEY}-p"));
    app.until(field, |e| e["focused"] == true);
    app.tell("key escape");
    app.until(field, Value::is_null);
    app.tell("wait 300");
    app.tell("click role:button label:'Search in project'");
    app.until(field, |e| e["focused"] == true);
}
