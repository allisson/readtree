//! Reads Markdown in the real window (docs/spec.md, D1 to D4, C4, C8 and C9).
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

#[test]
fn a_document_follows_links_and_shows_images() {
    let dir = TempDir::new("links");
    let home = TempDir::new("links-home");
    let project = dir.0.join("project");
    fs::create_dir_all(project.join("docs")).unwrap();
    // The height of the page says which images show.
    let svg = |height: u32, inside: &str| {
        let size = format!("width='100' height='{height}'");
        format!("<svg xmlns='http://www.w3.org/2000/svg' {size}>{inside}</svg>")
    };
    let shape = "<path fill='#38f' d='M0 0h100v100z'/><text y='90'>Text</text>";
    let image = project.join("docs/tall image.svg");
    fs::write(&image, svg(3_000, shape)).unwrap();
    fs::write(dir.0.join("outside.svg"), svg(9_000, shape)).unwrap();
    let fill = "Text.\n\n".repeat(60);
    let start = format!(
        "# Start\n\n[to-part](#part-1) [to-other](docs/other.md#last-part) \
         [to-code](docs/code.rs) [to-outside](../outside.svg) [to-web](https://example.com)\n\n\
         ![one](docs/tall%20image.svg) ![two](../outside.svg) ![three](missing.png)\n\n\
         ![four](https://example.com/a.svg)\n\n{fill}## Part\n\n{fill}## Part\n\n{fill}"
    );
    let other = format!("# Other\n\n[back](../start.md)\n\n{fill}## Last part\n\n{fill}");
    fs::write(project.join("start.md"), &start).unwrap();
    fs::write(project.join("docs/other.md"), other).unwrap();
    fs::write(project.join("docs/code.rs"), "fn main() {}\n").unwrap();
    let before: Vec<_> = snapshot(&dir.0).into_keys().collect();

    let mut command = Command::new(APP);
    command.arg(project.join("start.md"));
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 600");
    let tabs = |app: &mut App| app.tell("find role:tab")["count"].as_u64().unwrap();
    // The text alone is about 5500 high, and the image comes later.
    let (_, end) = until_page(&mut app, |now, end| now == 0. && end > 7_000.);
    assert!(end < 15_000., "the image from outside shows: {end}");
    if let Some(picture) = std::env::var_os("DOCUMENT_PICTURE") {
        app.tell(&format!("screenshot '{}'", picture.display()));
    }

    // The driver does not see links, but Tab goes to each one, in the order of the text.
    let follow = |app: &mut App, tab: &str, link: usize| {
        app.tell(&format!("click role:tab label:{tab}"));
        until_page(app, |_, _| true);
        app.tell(&format!("key home{} enter", " tab".repeat(link)));
    };
    let [part, other, code, outside, web] = [1, 2, 3, 4, 5];
    // Addresses outside the project do nothing.
    let count = tabs(&mut app);
    for link in [outside, web] {
        follow(&mut app, "start.md", link);
        app.tell("wait 300");
        assert_eq!(tabs(&mut app), count);
        until_page(&mut app, |now, _| now == 0.);
    }
    // The second of two sections with the same name.
    follow(&mut app, "start.md", part);
    until_page(&mut app, |now, _| now > 3_500.);
    // First the heading shows, and then it goes to the top.
    app.tell("wait 500");
    let (place, _) = until_page(&mut app, |now, _| now > 3_500.);
    // Two of the three parts are above it, and each one is as long as the last.
    assert!((place - 3_000.) / (end - 3_000.) > 0.55 && place < end - 500.);
    // The keyboard is in the document, and not in the link that is off the page.
    app.tell("key up");
    until_page(&mut app, |now, _| now < place);
    app.tell("key down");
    until_page(&mut app, |now, _| now == place);
    app.tell(&format!("click {SOURCE}"));
    app.tell(&format!("click {READING}"));
    until_page(&mut app, |now, _| now == place);

    // An image that changes on the disk changes here. The height is only near the real one, until every
    // part was on the screen once.
    app.tell("key home");
    let (_, tall) = until_page(&mut app, |now, _| now == 0.);
    fs::write(&image, svg(1_000, shape)).unwrap();
    let (_, short) = until_page(&mut app, |_, end| end < tall - 1_000.);
    fs::write(&image, svg(3_000, shape)).unwrap();
    until_page(&mut app, |_, end| end > short + 1_000.);

    follow(&mut app, "start.md", other);
    // Its section is in the middle, so only at the top of the page it is this far.
    let at_top = |now, end| now > end / 2. + 100. && now < end - 100. && end < 5_000.;
    until_page(&mut app, at_top);
    app.tell("wait 500");
    let (last, end) = until_page(&mut app, at_top);
    follow(&mut app, "other.md", 1);
    app.until("find role:tab label:start.md", |e| e["selected"] == true);
    // A section also leaves the source.
    app.tell("click role:tab label:other.md");
    app.tell(&format!("click {SOURCE}"));
    follow(&mut app, "start.md", other);
    until_page(&mut app, |now, new_end| now == last && new_end == end);
    follow(&mut app, "start.md", code);
    let source = app.until(EDITOR, |e| e["value"] == "fn main() {}\n");
    assert_eq!(source["focused"], true);
    // Two more files, and code has no Reading and Source.
    assert_eq!(tabs(&mut app), count);
    assert!(snapshot(&dir.0).keys().eq(&before));
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}
