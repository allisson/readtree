//! Uses the settings screen in the real window (docs/spec.md, S1, S2, S5 and S6).
//!
//! `cargo test --features driver --test settings`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, snapshot};
use driver::{APP, App, KEY, set_home};
use serde_json::Value;
use std::fs;
use std::process::Command;

const EDITOR: &str = "find role:multilinetextinput";
/// The only function of each file has the only one.
const FOLD: &str = "find role:button label:Fold";

fn at(e: &Value, side: &str) -> f64 {
    e["bounds"][side].as_f64().unwrap()
}

#[test]
fn the_settings_apply_at_once_and_stay() {
    let dir = TempDir::new("settings");
    let home = TempDir::new("settings-home");
    let project = dir.0.join("one");
    fs::create_dir(&project).unwrap();
    let lines = |n: usize| "const A: u8 = 1;\n".repeat(n);
    let function = "fn f() {\n    1;\n}\n";
    let long = format!("{}{function}{}", lines(300), lines(300));
    let short = format!("{}{function}", lines(8));
    fs::write(project.join("long.rs"), &long).unwrap();
    fs::write(project.join("short.rs"), &short).unwrap();
    let before = snapshot(&dir.0);
    let file = home.0.join(if cfg!(target_os = "macos") {
        "Library/Application Support/readtree/settings.txt"
    } else {
        "readtree/settings.txt"
    });
    let start = |folders: &[&std::path::Path]| {
        let mut command = Command::new(APP);
        command.args(folders);
        set_home(&mut command, &home.0);
        let mut app = App::start(command);
        app.tell("wait 500");
        app.tell("resize 1000 700");
        app
    };
    let quit = |mut app: App| {
        app.tell("quit");
        assert!(app.child.wait().unwrap().success());
        fs::read_to_string(&file).unwrap()
    };
    let choose = |app: &mut App, button: &str, option: &str| {
        app.tell(&format!("click role:button label:'{button}'"));
        let option = format!("role:menuitem label:'{option}'");
        app.until(&format!("find {option}"), |e| !e.is_null());
        app.tell(&format!("click {option}"));
    };
    let settings = format!("key {KEY}-,");
    let appearance = "find role:switch label:Ligatures";

    let mut app = start(&[&project]);
    let mut normal = Value::Null;
    for (name, text) in [("short.rs", &short), ("long.rs", &long)] {
        let row = format!("role:treeitem label:{name}");
        app.until(&format!("find {row}"), |e| !e.is_null());
        app.tell(&format!("click {row}"));
        app.until(EDITOR, |e| e["value"] == text.as_str());
        if name == "short.rs" {
            normal = app.until(FOLD, |e| !e.is_null());
        }
    }
    app.tell("click role:tab label:long.rs");
    app.tell("wait 300");
    app.tell("scroll role:multilinetextinput 0 -6230");
    let line = app.until(FOLD, |e| !e.is_null());

    // The settings take the place of the file, whose shortcuts stop. Escape brings it back as it was.
    app.tell(&settings);
    app.until("find role:treeitem label:General", |e| !e.is_null());
    assert_eq!(app.tell(EDITOR)["count"], 0);
    app.tell("wait 200");
    app.tell(&format!("key {KEY}-w"));
    app.tell("key escape");
    let back = app.until(EDITOR, |e| e["value"] == long.as_str());
    assert_eq!(back["focused"], true);
    app.until(FOLD, |e| !e.is_null() && at(e, "y") == at(&line, "y"));

    // The arrows go to another section. Each change is in the file, on the disk, without a button to save.
    app.tell("click role:button label:Settings");
    app.until("find role:treeitem label:Appearance", |e| !e.is_null());
    app.tell("wait 200");
    app.tell("key down");
    app.until(appearance, |e| !e.is_null());
    choose(&mut app, "Line height: Normal", "Relaxed");
    let relaxed = "find role:button label:'Line height: Relaxed'";
    app.until(relaxed, |e| !e.is_null());
    app.tell("click role:switch label:Ligatures");
    app.tell("click role:textinput label:'Code font'");
    app.tell("type 'No Such = Font '");
    let font = "find role:textinput label:'Code font'";
    app.until(font, |e| e["value"] == "No Such = Font ");
    if let Some(picture) = std::env::var_os("SETTINGS_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    // From the text field too.
    app.tell("key escape");
    app.until(EDITOR, |e| e["value"] == long.as_str());
    // The same line is still there, in a taller text.
    app.until(FOLD, |e| {
        !e.is_null() && (at(e, "y") - at(&line, "y")).abs() < 20.
    });
    // The other tab too: the 8 lines and a half before the button have 25 pixels, and not 21. The font that does not
    // exist changes nothing, so the numbers take the same space.
    let top = |app: &mut App| at(&app.until(EDITOR, |e| !e.is_null()), "y");
    app.tell("click role:tab label:short.rs");
    app.until(EDITOR, |e| e["value"] == short.as_str());
    app.tell("wait 300");
    let start_of_text = top(&mut app);
    let tall = app.until(FOLD, |e| !e.is_null());
    assert_eq!(at(&tall, "x"), at(&normal, "x"));
    let [normal, tall] = [&normal, &tall].map(|e| at(e, "y") - start_of_text);
    assert!((33. ..38.).contains(&(tall - normal)), "{normal} {tall}");

    app.tell(&settings);
    app.until(relaxed, |e| !e.is_null());
    app.tell("click role:treeitem label:General");
    choose(
        &mut app,
        "When the app opens: Resume where I left off",
        "Start empty",
    );
    app.until(
        "find role:button label:'When the app opens: Start empty'",
        |e| !e.is_null(),
    );
    assert_eq!(
        quit(app),
        "theme = system\ntext-size = 14\nline-height = relaxed\nligatures = off\n\
         when-opened = empty\ncode-font = No Such = Font\n"
    );

    // It starts empty, and the project is a recent one. The other choices are the same.
    let mut app = start(&[]);
    app.until("find role:button label:one", |e| !e.is_null());
    assert_eq!(app.tell("find role:tree")["count"], 0);
    app.tell("click role:button label:one");
    app.until("find role:treeitem label:short.rs", |e| !e.is_null());
    app.tell("click role:treeitem label:short.rs");
    app.until(FOLD, |e| {
        !e.is_null() && (at(e, "y") - start_of_text - tall).abs() < 1.
    });
    // Restoring reaches every section, from any of them.
    app.tell(&settings);
    app.tell("click role:button label:'Restore defaults'");
    app.tell("click role:treeitem label:Appearance");
    app.until("find role:button label:'Line height: Normal'", |e| {
        !e.is_null()
    });
    app.until(font, |e| e["value"] == "");
    // Going to a project closes the settings.
    app.tell(&format!("key {KEY}-1"));
    app.until(FOLD, |e| {
        !e.is_null() && (at(e, "y") - start_of_text - normal).abs() < 1.
    });
    assert_eq!(
        quit(app),
        "theme = system\ntext-size = 14\nline-height = normal\nligatures = on\n\
         when-opened = resume\ncode-font = \n"
    );
    assert_eq!(before, snapshot(&dir.0));
}
