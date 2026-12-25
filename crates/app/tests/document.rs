//! Reads Markdown in the real window (docs/spec.md, D1, D2, C4, C8 and C9).
//!
//! `cargo test --features driver --test document`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, snapshot};
use driver::{APP, App, KEY, set_home};
use serde_json::Value;
use std::fs;
use std::process::Command;

const DOCUMENT: &str = "find role:document";
const EDITOR: &str = "find role:multilinetextinput";
const READING: &str = "role:tab label:Reading";
const SOURCE: &str = "role:tab label:Source";

/// How far the page is, and how far it can go.
fn page(document: &Value) -> Option<(f64, f64)> {
    let (now, end) = document["value"].as_str()?.split_once('/')?;
    Some((now.parse().unwrap(), end.parse().unwrap()))
}

#[track_caller]
fn until_page(app: &mut App, check: impl Fn(f64, f64) -> bool) -> (f64, f64) {
    let found = app.until(DOCUMENT, |d| {
        page(d).is_some_and(|(now, end)| check(now, end))
    });
    page(&found).unwrap()
}

#[test]
fn a_document_shows_formatted_or_as_its_source() {
    let dir = TempDir::new("document");
    let home = TempDir::new("document-home");
    let part = |n: usize| format!("## Part {n}\n\nSome *text* of part {n}.\n\n");
    let parts = |n: usize| (0..n).map(part).collect::<String>();
    let start = "---\ntitle: One\n---\n# One\n\n![remote](https://example.com/a.png)\n\n";
    // Over 4 KB, GPUI Kit reads it outside the interface thread.
    let long = format!("{start}{}", parts(200));
    let file = dir.0.join("one.md");
    fs::write(&file, &long).unwrap();
    fs::write(dir.0.join("two.md"), "# Two\n").unwrap();
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&dir.0);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 600");
    for name in ["two.md", "one.md"] {
        let row = format!("role:treeitem label:{name}");
        app.until(&format!("find {row}"), |e| !e.is_null());
        app.tell(&format!("click {row}"));
        app.until(DOCUMENT, |e| !e.is_null());
        assert_eq!(app.tell(EDITOR)["count"], 0);
    }
    if let Some(picture) = std::env::var_os("DOCUMENT_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    let (_, end) = until_page(&mut app, |now, end| now == 0. && end > 5_000.);

    // From the tree, the row of tabs and the two choices come before the document.
    app.tell("key tab tab tab pagedown");
    let (one_page, _) = until_page(&mut app, |now, _| now > 100.);
    app.tell("key space");
    until_page(&mut app, |now, _| (now - one_page * 2.).abs() < 2.);
    app.tell("key pageup down up");
    until_page(&mut app, |now, _| (now - one_page).abs() < 2.);
    app.tell("key end");
    until_page(&mut app, |now, end| now == end);
    app.tell("key home");
    until_page(&mut app, |now, _| now == 0.);
    app.tell("scroll role:document 0 -3000");
    let (place, _) = until_page(&mut app, |now, _| now > 2_000.);
    // Each new size of the text takes more space, and the page goes on with the same part of it.
    app.tell("click role:button label:A+");
    let (larger, larger_end) = until_page(&mut app, |_, larger| larger > end);
    assert!((larger / larger_end - place / end).abs() < 0.01);
    app.tell("click role:button label:A−");
    until_page(&mut app, |now, now_end| {
        (now - place).abs() < 40. && now_end == end
    });

    // The choice is only of this tab, and each view keeps its place.
    let (place, _) = until_page(&mut app, |_, _| true);
    app.tell(&format!("click {SOURCE}"));
    let source = app.until(EDITOR, |e| e["value"] == long.as_str());
    assert_eq!(source["focused"], true);
    assert_eq!(app.tell(DOCUMENT)["count"], 0);
    app.tell("click role:tab label:two.md");
    until_page(&mut app, |now, end| now == 0. && end == 0.);
    app.tell("click role:tab label:one.md");
    app.until(EDITOR, |e| e["value"] == long.as_str());
    app.tell(&format!("click {READING}"));
    until_page(&mut app, |now, _| now == place);

    // Finding happens in the source, and so does a result of the project search.
    app.tell(&format!("key {KEY}-f"));
    app.until(EDITOR, |e| !e.is_null());
    app.tell("wait 300");
    app.tell("type 'of part 150'");
    app.until("find role:label", |e| e["value"] == "1/1");
    app.tell("key escape");
    app.tell(&format!("click {READING}"));
    until_page(&mut app, |now, _| now == place);
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("type '# Two'");
    app.until("find role:listitem", |e| e["label"] == "two.md:1 # Two");
    app.tell("key tab tab down enter");
    app.until(EDITOR, |e| e["value"] == "# Two\n");
    assert_eq!(before, snapshot(&dir.0));

    // The page stays in its place when the file changes, on the screen or not.
    let more = format!("{start}{}", parts(300));
    fs::write(&file, &more).unwrap();
    app.tell("wait 1000");
    app.tell("click role:tab label:one.md");
    until_page(&mut app, |now, now_end| now == place && now_end > end);
    fs::write(&file, &long).unwrap();
    until_page(&mut app, |now, now_end| now == place && now_end == end);
    // A very large one shows only its source, until it is small again.
    fs::write(&file, format!("{start}{}", parts(30_000))).unwrap();
    app.until(EDITOR, |e| !e.is_null());
    assert_eq!(app.tell(&format!("find {READING}"))["count"], 0);
    fs::write(&file, "# Small\n").unwrap();
    until_page(&mut app, |now, end| now == 0. && end == 0.);
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}
