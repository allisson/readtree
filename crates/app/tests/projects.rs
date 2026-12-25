//! Uses several projects in the real window. Each one comes back as it was (docs/spec.md, P1, P2 and P4).
//!
//! `cargo test --features driver --test projects`.

#[path = "../../core/tests/common/mod.rs"]
mod common;
mod driver;

use common::{TempDir, build, snapshot};
use driver::{APP, App, KEY, set_home};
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
    app.tell("key tab tab down enter");
    app.until(editor, |e| e["value"] == text.as_str());
    app.tell("wait 500");
    app.tell("key tab tab");
    let fold = "find role:button label:Fold";
    let top = |e: &Value| e["bounds"]["y"].as_f64();
    // The cursor stays at the end, and the wheel goes back to the only function, 294 lines of 21 pixels up.
    app.tell("scroll role:multilinetextinput 0 6174");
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
    app.tell("click role:button label:'Close project'");
    app.until(editor, |e| e["value"] == "second.txt" || e.is_null());
    assert_eq!(app.tell("find role:button label:two")["count"], 1);
    app.tell(&format!("key {key}-2"));
    app.until(editor, |e| e["value"] == "second.txt");
    app.tell(&format!("key {key}-3"));
    app.until(editor, |e| e["value"] == "second.txt");
    for _ in 0..2 {
        app.tell("click role:button label:'Close project'");
    }
    app.until("find role:button label:'Close project'", Value::is_null);
    assert_eq!(app.tell("find role:tree")["count"], 0);
    assert_eq!(before, snapshot(&dir.0));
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
