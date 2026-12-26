//! Uses the settings screen in the real window (docs/spec.md, S1, S2, S3, S5, S6 and section 6).
//!
//! `cargo test --features driver --test settings`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, git, snapshot};
use driver::{APP, App, KEY, set_home, settings_file};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

const EDITOR: &str = "find role:multilinetextinput";
/// The only function of each file has the only one.
const FOLD: &str = "find role:button label:Fold";

fn at(e: &Value, side: &str) -> f64 {
    e["bounds"][side].as_f64().unwrap()
}

fn start(home: &TempDir, folders: &[&Path]) -> App {
    let mut command = Command::new(APP);
    command.args(folders);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 700");
    app
}

fn choose(app: &mut App, button: &str, option: &str) {
    app.tell(&format!("click role:button label:'{button}'"));
    let option = format!("role:menuitem label:'{option}'");
    app.until(&format!("find {option}"), |e| !e.is_null());
    app.tell(&format!("click {option}"));
}

#[test]
fn the_keyboard_closes_the_settings_and_scrolls_the_shortcuts() {
    let (dir, home) = (TempDir::new("keyboard"), TempDir::new("keyboard-home"));
    let mut app = start(&home, &[&dir.0]);
    let settings = format!("key {KEY}-,");
    let close = "find role:button label:'Close settings'";
    app.until("find role:tree", |e| !e.is_null());

    // From a button out of the settings too, where Tab goes after the last section.
    app.tell(&settings);
    app.until(close, |e| !e.is_null());
    app.tell("wait 200");
    app.tell("key end");
    app.tell("key tab");
    app.until(close, |e| e["focused"] == true);
    app.tell("key escape");
    app.until(close, Value::is_null);

    // The list does not fit, and has nothing for Tab to stop at.
    app.tell("resize 760 380");
    app.tell(&settings);
    app.until(close, |e| !e.is_null());
    app.tell("wait 200");
    app.tell("key end");
    let first = "find role:group label:'Go to file'";
    let top = app.until(first, |e| !e.is_null());
    app.tell("key pagedown");
    app.until(first, |e| e.is_null() || at(e, "y") < at(&top, "y"));
    app.tell("key pageup");
    app.until(first, |e| !e.is_null() && at(e, "y") == at(&top, "y"));
}

#[test]
fn the_language_changes_at_once_and_stays() {
    let (dir, home) = (TempDir::new("language"), TempDir::new("language-home"));
    fs::write(dir.0.join("a.txt"), "a\n").unwrap();
    let mut app = start(&home, &[&dir.0]);
    let label = |role: &str, label: &str| format!("find role:{role} label:'{label}'");
    let shows = |app: &mut App, role: &str, name: &str| {
        app.until(&label(role, name), |e| !e.is_null());
    };
    // The panel exists before the change, and its field keeps the text it was created with.
    app.tell(&format!("key {KEY}-shift-f"));
    shows(&mut app, "textinput", "Search the project");
    app.tell(&format!("key {KEY}-,"));
    shows(&mut app, "treeitem", "General");
    choose(&mut app, "Language: English", "Português (Brasil)");
    shows(&mut app, "treeitem", "Geral");
    shows(&mut app, "button", "Fechar as configurações");
    app.until(&label("treeitem", "General"), Value::is_null);
    app.tell("key escape");
    shows(&mut app, "tab", "Alterações");
    shows(&mut app, "textinput", "Buscar no projeto");
    // To look at the longer texts, in the smallest side panel and in each section of the settings.
    if let Ok(folder) = std::env::var("LANGUAGE_PICTURES") {
        app.tell("wait 300");
        app.tell(&format!("screenshot {folder}/project.png"));
        app.tell(&format!("key {KEY}-,"));
        for name in ["Geral", "Aparência", "Leitura", "Diff", "Atalhos"] {
            shows(&mut app, "treeitem", name);
            app.tell(&format!("click role:treeitem label:'{name}'"));
            app.tell("wait 300");
            app.tell(&format!("screenshot {folder}/{name}.png"));
        }
    }
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
    let saved = fs::read_to_string(settings_file(&home.0)).unwrap();
    assert!(saved.starts_with("language = pt-BR\n"), "{saved}");

    let mut app = start(&home, &[]);
    shows(&mut app, "tab", "Alterações");
    app.tell(&format!("key {KEY}-,"));
    shows(&mut app, "button", "Idioma: Português (Brasil)");
    choose(&mut app, "Idioma: Português (Brasil)", "English");
    shows(&mut app, "treeitem", "General");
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
    let file = settings_file(&home.0);
    let start = |folders: &[&Path]| start(&home, folders);
    let quit = |mut app: App| {
        app.tell("quit");
        assert!(app.child.wait().unwrap().success());
        fs::read_to_string(&file).unwrap()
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
    app.tell("click role:textinput label:'Document font'");
    app.tell("type Neither");
    let document_font = "find role:textinput label:'Document font'";
    app.until(document_font, |e| e["value"] == "Neither");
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
        "language = en\ntheme = system\ntext-size = 14\nline-height = relaxed\nligatures = off\n\
         when-opened = empty\ncode-font = No Such = Font\n\
         document-font = Neither\nwrap-lines = off\nline-numbers = on\ntab-width = 4\n\
         open-markdown-in = reading\ndiff-format = unified\ndiff-lines = 3\n"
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
    // shortcut: this also restores the language of the system, so the test needs one in English. Give the
    // app another way to know it if someone with a system in Portuguese runs the tests.
    app.tell(&settings);
    app.tell("click role:button label:'Restore defaults'");
    app.tell("click role:treeitem label:Appearance");
    app.until("find role:button label:'Line height: Normal'", |e| {
        !e.is_null()
    });
    app.until(font, |e| e["value"] == "");
    app.until(document_font, |e| e["value"] == "");
    // Going to a project closes the settings.
    app.tell(&format!("key {KEY}-1"));
    app.until(FOLD, |e| {
        !e.is_null() && (at(e, "y") - start_of_text - normal).abs() < 1.
    });
    assert_eq!(
        quit(app),
        "language = system\ntheme = system\ntext-size = 14\nline-height = normal\nligatures = on\n\
         when-opened = resume\ncode-font = \ndocument-font = \n\
         wrap-lines = off\nline-numbers = on\ntab-width = 4\nopen-markdown-in = reading\n\
         diff-format = unified\ndiff-lines = 3\n"
    );
    assert_eq!(before, snapshot(&dir.0));
}

#[test]
fn the_reading_settings_keep_the_text_at_the_top() {
    let dir = TempDir::new("reading");
    let home = TempDir::new("reading-home");
    // Each of these takes many rows when it wraps, above the function and below it.
    let long = format!("const A: &str = \"{}\";\n", "word ".repeat(100));
    let function = "\tfn f() {\n1;\n}\n";
    // The row of tabs also wraps, in more rows when they are wider.
    let functions = format!("{function}{}//\n{function}", "\t".repeat(30));
    let code = format!("{}{functions}{}", long.repeat(200), long.repeat(200));
    let huge = format!("{function}//{}\n", "a ".repeat(5_000));
    let file = dir.0.join("code.rs");
    fs::write(&file, &code).unwrap();
    fs::write(dir.0.join("huge.rs"), &huge).unwrap();

    let mut app = start(&home, &[&dir.0]);
    for (name, text) in [("huge.rs", &huge), ("code.rs", &code)] {
        let row = format!("role:treeitem label:{name}");
        app.until(&format!("find {row}"), |e| !e.is_null());
        app.tell(&format!("click {row}"));
        app.until(EDITOR, |e| e["value"] == text.as_str());
    }
    app.tell("wait 300");
    // The function is the first line of the page, at 200 lines of 21 pixels.
    app.tell("scroll role:multilinetextinput 0 -4200");
    let before = app.until(FOLD, |e| !e.is_null());
    let change = |app: &mut App, change: &dyn Fn(&mut App)| {
        app.tell(&format!("key {KEY}-,"));
        app.until("find role:treeitem label:Reading", |e| !e.is_null());
        app.tell("click role:treeitem label:Reading");
        app.until("find role:switch label:'Line numbers'", |e| !e.is_null());
        change(app);
        app.tell("wait 200");
        app.tell("key escape");
        app.until(EDITOR, |e| !e.is_null());
        app.tell("wait 300");
    };
    let same_place = |app: &mut App, why: &str| {
        let now = app.until(FOLD, |e| !e.is_null());
        let moved = at(&now, "y") - at(&before, "y");
        assert!(moved.abs() < 2., "{why}: {moved}");
    };
    let wrap = |app: &mut App| {
        app.tell("click role:switch label:'Wrap long lines'");
    };
    let height = |app: &mut App| at(&app.until(EDITOR, |e| !e.is_null()), "height");
    // The notice takes more than this. A small screen may take a pixel when the window changes.
    let without_notice = height(&mut app) - 20.;
    change(&mut app, &wrap);
    same_place(&mut app, "wrapped");
    // Another size of the text and of the window changes where every line wraps.
    app.tell("click role:button label:A+");
    app.tell("wait 300");
    same_place(&mut app, "larger text");
    app.tell("click role:button label:A−");
    app.tell("resize 800 700");
    app.tell("wait 300");
    same_place(&mut app, "narrow window");
    app.tell("resize 1000 700");
    app.tell("wait 300");
    let between = |app: &mut App| {
        let buttons = app.tell(FOLD);
        at(&buttons["elements"][1], "y") - at(&buttons["elements"][0], "y")
    };
    let narrow_tabs = between(&mut app);
    change(&mut app, &|app| {
        choose(app, "Tab width: 4", "8");
        app.tell("click role:switch label:'Line numbers'");
    });
    same_place(&mut app, "tabs and numbers");
    assert!(between(&mut app) > narrow_tabs + 20.);
    if let Some(picture) = std::env::var_os("SETTINGS_PICTURE") {
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    // Without the column of the numbers, the button that folds is more to the left.
    let now = app.until(FOLD, |e| !e.is_null());
    assert!(at(&now, "x") < at(&before, "x") - 10.);

    // A notice takes some space of the file with a huge line, even when the line comes later.
    app.tell("click role:tab label:huge.rs");
    app.until(EDITOR, |e| e["value"] == huge.as_str());
    app.tell("wait 300");
    assert!(height(&mut app) < without_notice);
    app.tell("click role:tab label:code.rs");
    app.until(EDITOR, |e| e["value"] == code.as_str());
    app.tell("wait 300");
    assert!(height(&mut app) > without_notice);
    same_place(&mut app, "back from another tab");
    // Without wrapping, the row of tabs is only one.
    let wrapped = between(&mut app);
    fs::write(&file, format!("{code}{huge}")).unwrap();
    app.until(EDITOR, |e| at(e, "height") < without_notice);
    app.tell("wait 300");
    assert!((between(&mut app) - 84.).abs() < 2.);
    fs::write(&file, &code).unwrap();
    app.until(EDITOR, |e| at(e, "height") > without_notice);
    app.tell("wait 300");
    assert!((between(&mut app) - wrapped).abs() < 2.);
    same_place(&mut app, "after the long line");

    // The list of shortcuts comes last.
    app.tell(&format!("key {KEY}-,"));
    app.until("find role:treeitem label:Shortcuts", |e| !e.is_null());
    app.tell("wait 200");
    app.tell("key end");
    app.until("find role:button label:'Restore defaults'", |e| e.is_null());
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}

#[test]
fn the_diff_settings_reach_the_open_tabs() {
    let dir = TempDir::new("diff-settings");
    let home = TempDir::new("diff-settings-home");
    git(&dir.0, &["init", "-q", "-b", "main"]);
    let write = |last: &str| {
        let same = "the same\n".repeat(40);
        for name in ["one.txt", "two.txt"] {
            fs::write(dir.0.join(name), format!("{same}{last}{same}{last}{same}")).unwrap();
        }
    };
    write("old\n");
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-q", "-m", "first"]);
    write("new\n");

    let open = |app: &mut App, name: &str| {
        app.tell("click role:tab label:Changes");
        let row = format!("role:listitem label:'Unstaged: {name}, Modified'");
        app.until(&format!("find {row}"), |e| !e.is_null());
        app.tell(&format!("click {row}"));
        app.until(&format!("find role:tab label:'{name} (changes)'"), |e| {
            e["selected"] == true
        });
        app.until("find role:group", |e| {
            e["label"] == "2 lines added, 2 removed"
        });
    };
    let is = |app: &mut App, format: &str, folded: Option<u8>| {
        app.until(&format!("find role:tab label:'{format}'"), |e| {
            e["selected"] == true
        });
        app.tell("wait 300");
        let buttons = app.tell("find role:button");
        let first = (buttons["elements"].as_array().unwrap().iter())
            .find_map(|e| e["label"].as_str().filter(|l| l.starts_with("Expand ")));
        let expected = folded.map(|n| format!("Expand {n} unchanged lines"));
        assert_eq!(first, expected.as_deref(), "{format}");
    };
    let settings = |app: &mut App| {
        app.tell(&format!("key {KEY}-,"));
        app.until("find role:treeitem label:Diff", |e| !e.is_null());
        app.tell("wait 200");
        app.tell("click role:treeitem label:Diff");
    };
    let picture = |app: &mut App, name: &str| {
        if let Ok(folder) = std::env::var("DIFF_PICTURES") {
            app.tell("wait 500");
            app.tell(&format!("screenshot {folder}/{name}.png"));
        }
    };

    let mut app = start(&home, &[&dir.0]);
    open(&mut app, "one.txt");
    is(&mut app, "Unified", Some(37));
    // The person chose the format of this tab.
    app.tell("click role:tab label:'Side by side'");
    app.tell("click role:tab label:Unified");
    open(&mut app, "two.txt");
    settings(&mut app);
    choose(&mut app, "Format: Unified", "Side by side");
    choose(&mut app, "Lines around each change: 3", "10");
    let ten = "find role:button label:'Lines around each change: 10'";
    app.until(ten, |e| !e.is_null());
    picture(&mut app, "settings");
    app.tell("key escape");
    is(&mut app, "Side by side", Some(30));
    app.tell("click role:tab label:'one.txt (changes)'");
    is(&mut app, "Unified", Some(30));

    settings(&mut app);
    choose(&mut app, "Lines around each change: 10", "Whole file");
    app.tell("wait 200");
    app.tell("key escape");
    is(&mut app, "Unified", None);
    app.tell("key f7");
    picture(&mut app, "whole");
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());

    // A new tab starts with them too.
    let mut app = start(&home, &[]);
    open(&mut app, "one.txt");
    is(&mut app, "Side by side", None);
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}
