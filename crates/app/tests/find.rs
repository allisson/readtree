//! Finds something inside what is on the screen: an expression, a text in the changes, and a symbol
//! (docs/spec.md, C10, G8 and N5).
//!
//! They copy the path to know the line of the cursor, so they are not with the test that reads what was copied.
//!
//! `cargo test --features driver --test find`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, git, snapshot};
use driver::{APP, App, BACK, KEY, set_home};
use serde_json::Value;
use std::fs;
use std::process::Command;

/// C10 and G8.
#[test]
fn finds_an_expression_in_a_file_and_in_its_changes() {
    let dir = TempDir::new("find-more");
    let home = TempDir::new("find-more-home");
    let project = dir.0.join("project");
    fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    // The changes are far from the start and from the end, so the other lines are collapsed.
    let fill = "same tide\n".to_string() + &"let a = 1;\n".repeat(150);
    let old = format!("{fill}old TIDE7\n{fill}");
    let new = format!("{fill}new tide8 and tide9\n{fill}");
    fs::write(project.join("a.rs"), &old).unwrap();
    git(&project, &["add", "."]);
    git(&project, &["commit", "-q", "-m", "first"]);
    fs::write(project.join("a.rs"), &new).unwrap();
    let mut command = Command::new(APP);
    command.arg(&project);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("resize 1100 600");
    app.until("find role:treeitem label:a.rs", |e| !e.is_null());
    let before = snapshot(&dir.0);
    let says = |app: &mut App, total: &str| {
        app.until("find role:label", |e| e["value"] == total);
    };
    let field = "find role:textinput label:'Find in file'";
    let expression = "click role:button label:'Use a regular expression'";
    let line = |app: &mut App, expected: &str| {
        app.tell(&format!("key {KEY}-shift-l"));
        app.until("find role:status id:notice", |e| e["label"] == expected);
    };

    // In the file. The keyboard stays in the field.
    app.double_click("role:treeitem label:a.rs");
    app.until("find role:multilinetextinput", |e| {
        e["value"] == new.as_str()
    });
    app.tell("wait 500");
    app.tell(&format!("key {KEY}-f"));
    app.tell("type 'tide\\d'");
    says(&mut app, "0/0");
    app.tell(expression);
    says(&mut app, "1/2");
    line(&mut app, "Copied: a.rs:152");
    app.tell("wait 300");
    if let Ok(picture) = std::env::var("FIND_PICTURE") {
        app.tell(&format!("screenshot '{picture}-file.png'"));
    }
    app.tell("click role:button label:'Next match'");
    says(&mut app, "2/2");
    app.tell("click role:button label:'Next match'");
    says(&mut app, "1/2");
    // A mistake says why, and going back to literal text finds it with the search of the editor.
    app.tell(&format!("key {KEY}-f"));
    app.tell(&format!("key {KEY}-a"));
    app.tell("type 'tide('");
    says(&mut app, "0/0");
    app.until("find id:find-note", |e| {
        e["label"]
            .as_str()
            .is_some_and(|why| why.contains("unclosed"))
    });
    app.tell(expression);
    app.until("find id:find-note", Value::is_null);
    app.tell(&format!("key {KEY}-f"));
    app.tell(&format!("key {KEY}-a"));
    app.tell("type tide");
    app.until("find role:label", |e| {
        e["value"]
            .as_str()
            .is_some_and(|total| total.ends_with("/4"))
    });
    app.tell("key escape");
    app.until(field, Value::is_null);

    // A result of an expression in the project marks every other one of the file.
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("type 'tide\\d'");
    app.tell("key tab tab space");
    app.until("find role:listitem", |e| {
        e["label"]
            .as_str()
            .is_some_and(|l| l.starts_with("a.rs:152"))
    });
    app.tell("key tab tab tab down enter");
    app.tell("wait 700");
    app.tell(&format!("key {KEY}-f"));
    app.until(field, |e| e["value"] == "tide\\d");
    says(&mut app, "1/2");
    app.tell("key escape");

    // In the changes: both sides, and the lines that are collapsed.
    // The search of the project has buttons with the same names.
    app.tell("click role:tab label:Files");
    app.tell("click role:button label:'View changes'");
    app.until("find role:group", |e| {
        e["label"]
            .as_str()
            .is_some_and(|l| l.starts_with("1 line added"))
    });
    app.tell("wait 500");
    app.tell(&format!("key {KEY}-f"));
    app.until(field, |e| e["focused"] == true);
    app.tell("type tide");
    app.until("find role:label", |e| {
        e["value"]
            .as_str()
            .is_some_and(|total| total.ends_with("/5"))
    });
    app.tell("wait 300");
    if let Ok(picture) = std::env::var("FIND_PICTURE") {
        app.tell(&format!("screenshot '{picture}-diff.png'"));
    }
    app.tell(&format!("key {KEY}-a"));
    app.tell("type 'tide\\d'");
    app.tell(expression);
    says(&mut app, "1/3");
    app.tell("click role:button label:'Match case'");
    says(&mut app, "1/2");
    app.tell("click role:button label:'Match case'");
    // The changes on the screen are other ones now, and the search is done again.
    let newer = format!("{fill}new\n{fill}");
    fs::write(project.join("a.rs"), &newer).unwrap();
    says(&mut app, "1/1");
    fs::write(project.join("a.rs"), &new).unwrap();
    says(&mut app, "1/3");
    app.tell(&format!("key {KEY}-f"));
    app.tell("key enter enter");
    says(&mut app, "3/3");
    app.tell("key escape");
    app.until(field, Value::is_null);
    // It wrote the same text again, so only the date of the file and of its folder is another one.
    let after = snapshot(&dir.0);
    assert_eq!(before.len(), after.len());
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

/// The row is on the screen before GPUI Kit accepts to select it.
#[test]
fn enter_opens_a_row_as_soon_as_it_shows() {
    let dir = TempDir::new("quick-enter");
    let home = TempDir::new("quick-enter-home");
    let project = dir.0.join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("a.rs"), "struct Tide;\nfn high_tide() {}\n").unwrap();
    let mut command = Command::new(APP);
    command.arg(&project);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.until("find role:treeitem label:a.rs", |e| !e.is_null());
    app.double_click("role:treeitem label:a.rs");
    app.until("find role:multilinetextinput", |e| !e.is_null());
    for _ in 0..10 {
        app.tell(&format!("key {KEY}-p"));
        app.until("find role:textinput", |e| e["focused"] == true);
        app.tell("type '@high'");
        let row = "find label:'high_tide, function, 2'";
        // Without the pause of `until`, which is longer than what this looks for.
        while app.tell(row)["count"] == 0 {}
        app.tell("key enter");
        app.until(row, Value::is_null);
        app.until("find role:textinput", Value::is_null);
    }
}
