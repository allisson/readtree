//! Edits an allowed file in the real window, from the keyboard (docs/spec.md, section 4.10).
//!
//! `cargo test --features driver --test edit`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, snapshot};
use driver::{APP, App, KEY, set_home, settings_file};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

const EDITOR: &str = "find role:multilinetextinput";
const TITLE: &str = "find role:alertdialog";

fn start(folders: &[&Path], home: &TempDir) -> App {
    let mut command = Command::new(APP);
    command.args(folders);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1100 600");
    app
}

fn is(text: &str) -> impl Fn(&Value) -> bool {
    move |e: &Value| e["value"] == text
}

#[track_caller]
fn until_tab(app: &mut App, label: &str) {
    app.until(&format!("find role:tab label:'{label}'"), |e| !e.is_null());
}

/// Opens a file of the tree, with the keyboard in the text, and lets the person edit it.
#[track_caller]
fn allow(app: &mut App, name: &str) {
    app.until(&format!("find role:treeitem label:{name}"), |e| {
        !e.is_null()
    });
    app.double_click(&format!("role:treeitem label:{name}"));
    until_tab(app, name);
    app.tell("wait 300");
    app.tell(&format!("key {KEY}-e"));
    until_tab(app, &format!("{name}, Editing"));
    app.until(EDITOR, |e| e["focused"] == true);
}

/// Answers the question about the text that was not saved.
#[track_caller]
fn answer(app: &mut App, button: &str) {
    let button = format!("role:button label:{button}");
    app.until(&format!("find {button}"), |e| !e.is_null());
    // It slides in.
    app.tell("wait 300");
    app.tell(&format!("click {button}"));
    app.until(&format!("find {button}"), Value::is_null);
    app.tell("wait 300");
}

/// The same as [`answer`], with the keyboard, which starts in Cancel.
#[track_caller]
fn press(app: &mut App, button: &str) {
    let find = format!("find role:button label:{button}");
    app.until("find role:button label:Cancel", |e| e["focused"] == true);
    app.tell("wait 300");
    for _ in 0..2 {
        if app.tell(&find)["elements"][0]["focused"] != true {
            app.tell("key tab");
        }
    }
    app.until(&find, |e| e["focused"] == true);
    app.tell("key enter");
    app.until(&find, Value::is_null);
}

#[track_caller]
fn until_disk(app: &mut App, file: &Path, text: &str) {
    for _ in 0..50 {
        if fs::read_to_string(file).unwrap() == text {
            return;
        }
        app.tell("wait 100");
    }
    assert_eq!(fs::read_to_string(file).unwrap(), text);
}

#[test]
fn only_the_allowed_file_changes_and_only_when_saved() {
    let (dir, home) = (TempDir::new("edit"), TempDir::new("edit-home"));
    let project = &dir.0;
    for (name, text) in [
        ("a.txt", "one\n"),
        ("b.txt", "two\n"),
        ("c.txt", "x\r\ny\r\n"),
        ("d.txt", "\tz\n"),
        ("e.md", "# Old\n"),
    ] {
        fs::write(project.join(name), text).unwrap();
    }
    let mut app = start(&[project], &home);
    let key = KEY;
    let before = snapshot(project);

    // Every file opens locked. The button of the footer says so.
    app.until("find role:treeitem label:b.txt", |e| !e.is_null());
    app.double_click("role:treeitem label:b.txt");
    app.until(EDITOR, is("two\n"));
    app.until("find role:button label:Read-only", |e| !e.is_null());
    allow(&mut app, "a.txt");
    app.until("find role:button label:Editing", |e| !e.is_null());
    app.tell("type 'new '");
    app.until(EDITOR, is("new one\n"));
    until_tab(&mut app, "a.txt, Not saved");
    // The other one is still locked, and has nothing to save.
    app.tell("key ctrl-tab");
    app.until(EDITOR, is("two\n"));
    app.tell(&format!("key x {key}-s"));
    app.tell("wait 300");
    app.until(EDITOR, is("two\n"));
    app.tell("key ctrl-shift-tab");
    app.until(EDITOR, is("new one\n"));
    assert_eq!(before, snapshot(project));
    app.tell(&format!("key {key}-s"));
    until_tab(&mut app, "a.txt, Editing");
    let mut after = snapshot(project);
    assert_eq!(fs::read(project.join("a.txt")).unwrap(), b"new one\n");
    let file = after.keys().find(|p| p.ends_with("a.txt")).unwrap().clone();
    after.insert(file.clone(), before[&file].clone());
    // The time of the folder does not change either, because nothing appears in it.
    assert_eq!(before, after);

    // Saving keeps what undo knows, and going back to the saved text leaves nothing to save.
    app.tell(&format!("key {key}-z"));
    until_tab(&mut app, "a.txt, Not saved");
    app.until(EDITOR, |e| e["value"] != "new one\n");
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-y"
    };
    app.tell(&format!("key {redo}"));
    app.until(EDITOR, is("new one\n"));
    until_tab(&mut app, "a.txt, Editing");
    // Tab indents, and Esc leaves the text.
    app.tell("key tab");
    app.until(EDITOR, |e| {
        e["value"] != "new one\n" && e["focused"] == true
    });
    app.tell(&format!("key {key}-z escape"));
    app.until(EDITOR, |e| {
        e["value"] == "new one\n" && e["focused"] == false
    });
    // Locked again, typing does nothing.
    app.tell(&format!("key {key}-e"));
    until_tab(&mut app, "a.txt");
    app.until(EDITOR, |e| e["focused"] == true);
    app.tell("key x");
    app.tell("wait 200");
    app.until(EDITOR, is("new one\n"));

    // The new lines are like the others.
    allow(&mut app, "c.txt");
    app.tell("key end enter n");
    app.tell(&format!("key {key}-s"));
    until_tab(&mut app, "c.txt, Editing");
    assert_eq!(fs::read(project.join("c.txt")).unwrap(), b"x\r\nn\r\ny\r\n");
    // The app saw its own change, and did not take the text, with what undo knows, for another.
    app.tell("wait 700");
    app.tell(&format!("key {key}-z"));
    until_tab(&mut app, "c.txt, Not saved");
    app.tell(&format!("key {key}-z {key}-z {key}-z {key}-s"));
    until_tab(&mut app, "c.txt, Editing");
    assert_eq!(fs::read(project.join("c.txt")).unwrap(), b"x\r\ny\r\n");
    // So is the space that Tab adds. A quote does not bring another one.
    allow(&mut app, "d.txt");
    app.tell("key tab");
    app.tell("type '\"'");
    app.until(EDITOR, is("\t\"\tz\n"));
    app.tell(&format!("key {key}-w"));
    answer(&mut app, "Discard");

    // The reading view shows the text that was not saved.
    allow(&mut app, "e.md");
    app.tell("key right right");
    app.tell("type 'Very '");
    app.until(EDITOR, is("# Very Old\n"));
    app.tell("click role:tab label:Reading");
    app.until(EDITOR, Value::is_null);
    app.tell("wait 300");
    if let Ok(picture) = std::env::var("EDIT_PICTURE") {
        app.tell(&format!("screenshot '{picture}-preview.png'"));
    }
    app.tell(&format!("key {key}-s"));
    until_tab(&mut app, "e.md, Editing");
    assert_eq!(fs::read(project.join("e.md")).unwrap(), b"# Very Old\n");

    // The permission does not come back with the session.
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
    let mut app = start(&[], &home);
    until_tab(&mut app, "e.md");
}

#[test]
fn the_disk_never_takes_text_without_asking() {
    let (dir, home) = (TempDir::new("edit-disk"), TempDir::new("edit-disk-home"));
    let file = dir.0.join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let mut app = start(&[&dir.0], &home);
    let key = KEY;
    let notice = "find role:group id:newer";

    // Without text to keep, the tab follows the disk.
    allow(&mut app, "a.txt");
    fs::write(&file, "two\n").unwrap();
    app.until(EDITOR, is("two\n"));
    app.tell("type 'my '");
    app.until(EDITOR, is("my two\n"));
    fs::write(&file, "three\n").unwrap();
    app.until(notice, |e| !e.is_null());
    if let Ok(picture) = std::env::var("EDIT_PICTURE") {
        app.tell(&format!("screenshot '{picture}-newer.png'"));
    }
    // Saving refuses, and the text stays.
    app.tell(&format!("key {key}-s"));
    app.tell("wait 500");
    app.until(EDITOR, is("my two\n"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "three\n");
    app.tell("click role:button label:Reload");
    app.until(EDITOR, |e| is("three\n")(e) && e["focused"] == true);
    app.until(notice, Value::is_null);
    until_tab(&mut app, "a.txt, Editing");

    app.tell("key home");
    app.tell("type 'my '");
    app.until(EDITOR, is("my three\n"));
    fs::write(&file, "four\n").unwrap();
    app.until(notice, |e| !e.is_null());
    app.tell("click role:button label:'Save over'");
    until_tab(&mut app, "a.txt, Editing");
    app.until(notice, Value::is_null);
    assert_eq!(fs::read_to_string(&file).unwrap(), "my three\n");
    // Without anything of the person to keep anymore, the version of the disk comes.
    app.tell("type 'x'");
    fs::write(&file, "five\n").unwrap();
    app.until(notice, |e| !e.is_null());
    app.tell("key backspace");
    app.until(EDITOR, is("five\n"));
    app.until(notice, Value::is_null);

    // The app does not create a file that went away.
    app.tell("key home x");
    app.until(EDITOR, is("xfive\n"));
    fs::remove_file(&file).unwrap();
    app.tell("wait 700");
    app.tell(&format!("key {key}-s"));
    app.tell("wait 500");
    assert!(!file.exists());
    app.until(EDITOR, is("xfive\n"));
    until_tab(&mut app, "a.txt, Not saved");
    // Nothing closes if saving fails.
    app.tell(&format!("key {key}-w"));
    answer(&mut app, "Save");
    app.until(EDITOR, is("xfive\n"));
    // It can be saved when the same file comes back.
    fs::write(&file, "five\n").unwrap();
    app.tell("wait 700");
    app.tell(&format!("key {key}-s"));
    until_tab(&mut app, "a.txt, Editing");
    assert_eq!(fs::read_to_string(&file).unwrap(), "xfive\n");
}

#[test]
fn closing_asks_first() {
    let (dir, home) = (TempDir::new("edit-close"), TempDir::new("edit-close-home"));
    let (project, other) = (dir.0.join("project"), dir.0.join("other"));
    for folder in [&project, &other] {
        fs::create_dir(folder).unwrap();
    }
    let (a, b) = (project.join("a.txt"), project.join("b.txt"));
    fs::write(&a, "one\n").unwrap();
    fs::write(&b, "two\n").unwrap();
    let mut app = start(&[&other, &project], &home);
    let key = KEY;

    allow(&mut app, "a.txt");
    app.tell("type 'x'");
    until_tab(&mut app, "a.txt, Not saved");
    app.tell(&format!("key {key}-w"));
    app.until(TITLE, |e| !e.is_null());
    if let Ok(picture) = std::env::var("EDIT_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{picture}-ask.png'"));
    }
    // Esc cancels, and the keyboard goes back to the text.
    app.tell("key escape");
    app.until(TITLE, Value::is_null);
    app.tell("wait 300");
    app.tell("type 'y'");
    app.until(EDITOR, is("xyone\n"));
    // Locking asks too. Discarding brings the text of the disk.
    app.tell(&format!("key {key}-e"));
    answer(&mut app, "Cancel");
    app.until(EDITOR, is("xyone\n"));
    app.tell(&format!("key {key}-e"));
    answer(&mut app, "Discard");
    until_tab(&mut app, "a.txt");
    app.until(EDITOR, |e| is("one\n")(e) && e["focused"] == true);
    // From the keyboard, each button does what it says.
    allow(&mut app, "b.txt");
    app.tell("type 'x'");
    app.until(EDITOR, is("xtwo\n"));
    app.tell(&format!("key {key}-w"));
    press(&mut app, "Save");
    app.until("find role:tab label:'b.txt, Not saved'", Value::is_null);
    until_disk(&mut app, &b, "xtwo\n");
    app.until("find role:tab label:'b.txt, Editing'", Value::is_null);
    allow(&mut app, "b.txt");
    app.tell("type 'z'");
    app.until(EDITOR, is("zxtwo\n"));
    app.tell(&format!("key {key}-w"));
    press(&mut app, "Discard");
    app.until("find role:tab label:'b.txt, Not saved'", Value::is_null);
    app.tell("wait 500");
    assert_eq!(fs::read_to_string(&b).unwrap(), "xtwo\n");

    // The project has two files to save.
    for name in ["a.txt", "b.txt"] {
        allow(&mut app, name);
        app.tell("key home p");
        until_tab(&mut app, &format!("{name}, Not saved"));
    }
    // Another project on the screen does not lose them.
    app.tell(&format!("key {key}-1"));
    app.until(EDITOR, Value::is_null);
    app.tell(&format!("key {key}-2"));
    app.until(EDITOR, is("pxtwo\n"));
    app.close_project();
    answer(&mut app, "Save");
    app.until("find role:treeitem label:a.txt", Value::is_null);
    until_disk(&mut app, &a, "pone\n");
    until_disk(&mut app, &b, "pxtwo\n");

    // Only macOS has a key to quit.
    if cfg!(target_os = "macos") {
        drop(app);
        let mut app = start(&[&project], &home);
        allow(&mut app, "a.txt");
        app.tell("key home q");
        until_tab(&mut app, "a.txt, Not saved");
        app.tell("key cmd-q");
        answer(&mut app, "Cancel");
        app.until(EDITOR, is("qpone\n"));
        app.tell("key cmd-q");
        app.until(TITLE, |e| !e.is_null());
        app.tell("wait 300");
        use std::io::Write as _;
        writeln!(app.stdin, "click role:button label:Save").unwrap();
        assert!(app.child.wait().unwrap().success());
        assert_eq!(fs::read_to_string(&a).unwrap(), "qpone\n");
    }
}

/// Closes the app without asking, as the system does.
fn end(mut app: App) {
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}

#[track_caller]
fn until_no_drafts(app: &mut App, drafts: &Path) {
    for _ in 0..50 {
        if !drafts.exists() {
            return;
        }
        app.tell("wait 100");
    }
    panic!("the drafts are still there");
}

#[test]
fn the_text_comes_back_after_the_system_closes_the_app() {
    let (dir, home) = (
        TempDir::new("edit-drafts"),
        TempDir::new("edit-drafts-home"),
    );
    let project = dir.0.join("project");
    fs::create_dir(&project).unwrap();
    let [a, b, c] = ["a.txt", "b.txt", "c.md"].map(|name| project.join(name));
    for file in [&a, &b, &c] {
        fs::write(file, "one\n").unwrap();
    }
    let drafts = settings_file(&home.0).with_file_name("drafts");
    let key = KEY;
    let notice = "find id:notice";
    let says = |name: &str| {
        let text = format!("Recovered the text of {name}, not saved yet");
        move |e: &Value| e["label"] == *text
    };

    let mut app = start(&[&project], &home);
    for name in ["a.txt", "b.txt", "c.md"] {
        allow(&mut app, name);
        app.tell("key home");
        app.tell("type 'my '");
        until_tab(&mut app, &format!("{name}, Not saved"));
    }
    let before = snapshot(&project);
    assert!(!drafts.exists());
    end(app);
    assert_eq!(snapshot(&project), before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&drafts).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Even to start empty. Another program changed a file meanwhile, and deleted another.
    fs::write(
        settings_file(&home.0),
        "language = en\nwhen-opened = empty\n",
    )
    .unwrap();
    fs::write(&b, "two\n").unwrap();
    fs::remove_file(&c).unwrap();
    let mut app = start(&[], &home);
    until_tab(&mut app, "a.txt, Not saved");
    app.until(EDITOR, is("my one\n"));
    app.until(notice, says("3 files"));
    assert_eq!(fs::read_to_string(&a).unwrap(), "one\n");
    if let Ok(picture) = std::env::var("EDIT_PICTURE") {
        app.tell(&format!("screenshot '{picture}-recovered.png'"));
    }
    app.tell(&format!("key {key}-s"));
    until_tab(&mut app, "a.txt, Editing");
    until_disk(&mut app, &a, "my one\n");
    app.until(notice, says("2 files"));
    app.tell("key ctrl-tab");
    app.until(EDITOR, is("my one\n"));
    app.until("find role:group id:newer", |e| !e.is_null());
    app.tell("click role:button label:Reload");
    app.until(EDITOR, is("two\n"));
    app.until(notice, says("c.md"));
    app.tell("key ctrl-tab");
    app.until(EDITOR, is("my one\n"));
    app.tell(&format!("key {key}-s"));
    app.tell("wait 500");
    assert!(!c.exists());
    until_tab(&mut app, "c.md, Not saved");
    app.tell(&format!("key {key}-w"));
    answer(&mut app, "Discard");
    app.until(notice, Value::is_null);
    until_no_drafts(&mut app, &drafts);

    // Without the folder, the text waits for it, even after quitting again.
    app.tell("click role:tab label:'a.txt, Editing'");
    app.until(EDITOR, is("my one\n"));
    app.tell(&format!("click {}", &EDITOR["find ".len()..]));
    app.tell("key home x");
    until_tab(&mut app, "a.txt, Not saved");
    end(app);
    let away = dir.0.join("away");
    fs::rename(&project, &away).unwrap();
    let missing = "find role:button label:'Try again'";
    for _ in 0..2 {
        let mut app = start(&[], &home);
        app.until(missing, |e| !e.is_null());
        app.until(notice, says("a.txt"));
        if cfg!(target_os = "macos") {
            use std::io::Write as _;
            writeln!(app.stdin, "key cmd-q").unwrap();
            assert!(app.child.wait().unwrap().success());
        } else {
            end(app);
        }
        assert!(drafts.exists());
    }
    let mut app = start(&[], &home);
    app.until(missing, |e| !e.is_null());
    // Removing the project asks first.
    app.tell("click role:button label:'Remove from sidebar'");
    answer(&mut app, "Cancel");
    fs::rename(&away, &project).unwrap();
    app.tell("click role:button label:'Try again'");
    until_tab(&mut app, "a.txt, Not saved");
    app.until(EDITOR, is("my one\nx"));
    if cfg!(target_os = "macos") {
        // What the person discards does not come back.
        app.tell("key cmd-q");
        app.until(TITLE, |e| !e.is_null());
        app.tell("wait 300");
        use std::io::Write as _;
        writeln!(app.stdin, "click role:button label:Discard").unwrap();
        assert!(app.child.wait().unwrap().success());
        assert!(!drafts.exists());
    }
    assert_eq!(fs::read_to_string(&a).unwrap(), "my one\n");
}

#[cfg(unix)]
#[test]
fn says_why_a_file_cannot_be_edited() {
    let (dir, home) = (TempDir::new("edit-no"), TempDir::new("edit-no-home"));
    fs::write(dir.0.join("a.txt"), "one\n").unwrap();
    std::os::unix::fs::symlink("a.txt", dir.0.join("link.txt")).unwrap();
    let mut app = start(&[&dir.0], &home);
    app.until("find role:treeitem label:link.txt", |e| !e.is_null());
    app.double_click("role:treeitem label:link.txt");
    app.until(EDITOR, is("one\n"));
    app.tell(&format!("key {KEY}-e"));
    app.until("find role:group id:not-allowed", |e| {
        e["label"]
            .as_str()
            .is_some_and(|l| l.contains("symbolic links"))
    });
    app.tell("click role:tab label:link.txt");
    app.tell("key x");
    app.tell("wait 200");
    app.until(EDITOR, is("one\n"));
}
