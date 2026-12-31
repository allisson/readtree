//! Reads Markdown in the real window (docs/spec.md, D1 to D5, C4, C8 and C9).
//!
//! `cargo test --features driver --test document`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, hostile_documents, snapshot};
use driver::{APP, App, KEY, set_home};
use serde_json::Value;
use std::fs;
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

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
        app.double_click(&row);
        app.until(DOCUMENT, |e| !e.is_null());
        assert_eq!(app.tell(EDITOR)["count"], 0);
    }
    if let Some(picture) = std::env::var_os("DOCUMENT_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    // The notice about the remote image takes some of the height of the page.
    app.until("find role:button label:'Load images'", |e| !e.is_null());
    let (_, end) = until_page(&mut app, |now, end| now == 0. && end > 5_000.);

    // From the tree, the row of tabs, the two choices and "Load images" come before the document.
    app.tell("key tab tab tab tab tab pagedown");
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

    // A result of the project search shows in the source.
    app.tell(&format!("key {KEY}-shift-f"));
    app.tell("type '# Two'");
    app.until("find role:listitem", |e| e["label"] == "two.md:1 # Two");
    app.tell("key tab tab tab tab tab down enter");
    app.until(EDITOR, |e| e["value"] == "# Two\n");
    // Its term goes to the bar of the file.
    app.tell("key right");
    app.tell(&format!("key {KEY}-f"));
    app.until("find role:textinput label:'Find in file'", |e| {
        e["value"] == "# Two"
    });
    app.until("find role:label", |e| e["value"] == "1/1");
    app.tell("key escape");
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
fn a_document_finds_text() {
    let dir = TempDir::new("find");
    let home = TempDir::new("find-home");
    let fill = |n: usize| (0..n).map(|n| format!("Line {n}.\n\n")).collect::<String>();
    let text = |start: &str, last: &str| {
        let (one, two) = (fill(100), fill(100));
        format!(
            "# {start}\n\nSome **bold** text and `a bold name`.\n\n{one}\
             A [link](https://example.com/hidden) with Bold text.\n\n{two}\
             ```rust\nlet bold = 1;\n```\n\n| Bold | b |\n| --- | --- |\n| embolden | {last} |\n"
        )
    };
    let file = dir.0.join("one.md");
    let old = text("One", "end");
    fs::write(&file, &old).unwrap();

    let mut command = Command::new(APP);
    command.arg(&file);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 600");
    app.until(DOCUMENT, |e| !e.is_null());
    let count = |app: &mut App, label: &str| {
        app.until("find role:label", |e| e["value"] == label);
    };
    let button = |name: &str| format!("role:button label:'{name}'");
    let field = "find role:textinput label:'Find in file'";

    // It finds the text as it shows, and not as the source has it.
    let find = format!("key {KEY}-f");
    app.tell(&find);
    app.until(field, |e| e["focused"] == true);
    assert_eq!(app.tell(EDITOR)["count"], 0);
    app.tell("type hidden");
    count(&mut app, "0/0");
    app.tell(&format!("key {KEY}-a"));
    app.tell("type '**bold'");
    count(&mut app, "0/0");
    app.tell(&format!("key {KEY}-a"));
    app.tell("type 'bold text'");
    count(&mut app, "1/2");
    until_page(&mut app, |now, _| now == 0.);
    app.tell("key enter");
    count(&mut app, "2/2");
    until_page(&mut app, |now, end| now > 1_000. && now < end - 1_000.);
    app.tell("key enter");
    count(&mut app, "1/2");
    until_page(&mut app, |now, _| now < 100.);

    // The options, the buttons and the way back.
    app.tell(&format!("key {KEY}-a"));
    app.tell("type bold");
    count(&mut app, "1/6");
    app.tell("key shift-enter");
    count(&mut app, "6/6");
    until_page(&mut app, |now, end| now > end - 500.);
    app.tell(&format!("click {}", button("Previous match")));
    count(&mut app, "5/6");
    app.tell(&format!("click {}", button("Next match")));
    count(&mut app, "6/6");
    app.tell("scroll role:document 0 90000");
    until_page(&mut app, |now, _| now == 0.);
    app.tell("wait 200");
    app.tell(&format!("click {}", button("Whole word")));
    count(&mut app, "1/5");
    app.tell(&format!("click {}", button("Match case")));
    count(&mut app, "1/3");
    if let Some(picture) = std::env::var_os("FIND_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }

    // The search follows the file, and stays in its match.
    app.tell(&format!("click {}", button("Next match")));
    app.tell(&format!("click {}", button("Next match")));
    count(&mut app, "3/3");
    let (place, _) = until_page(&mut app, |now, end| now > end - 500.);
    fs::write(&file, text("One", "bold")).unwrap();
    count(&mut app, "3/4");
    until_page(&mut app, |now, _| (now - place).abs() < 100.);
    fs::write(&file, &old).unwrap();
    count(&mut app, "3/3");

    // Esc closes it from any part of it, and the document has the keyboard again.
    app.tell("key escape");
    app.until(field, Value::is_null);
    app.tell("key home");
    until_page(&mut app, |now, _| now == 0.);
    app.tell("wait 200");
    app.tell(&find);
    app.until(field, |e| e["value"] == "bold" && e["focused"] == true);
    count(&mut app, "3/3");

    // The same bar looks in the other view, with the same options. The source has the same three.
    app.tell(&format!("click {SOURCE}"));
    app.until(EDITOR, |e| e["focused"] == true);
    count(&mut app, "1/3");
    app.tell(&find);
    app.until(field, |e| e["focused"] == true);
    app.tell("key enter enter");
    count(&mut app, "3/3");
    app.tell("key shift-enter");
    count(&mut app, "2/3");
    app.tell(&format!("click {}", button("Match case")));
    count(&mut app, "1/5");
    if let Some(picture) = std::env::var_os("FIND_SOURCE_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    app.tell(&find);
    app.tell("type hidden");
    count(&mut app, "1/1");
    app.tell(&format!("click {READING}"));
    count(&mut app, "0/0");
    app.until(field, |e| e["value"] == "hidden");
    // Closed in one, it is closed in the other, and still has the text.
    app.tell(&find);
    app.until(field, |e| e["focused"] == true);
    app.tell("key escape");
    app.until(field, Value::is_null);
    app.tell(&format!("click {SOURCE}"));
    app.until(EDITOR, |e| e["focused"] == true);
    app.tell("wait 500");
    assert_eq!(app.tell(field)["count"], 0);
    app.tell(&find);
    count(&mut app, "1/1");

    // A document that comes to show only its source is searched there, and the bar keeps the keyboard.
    app.tell(&format!("click {READING}"));
    count(&mut app, "0/0");
    app.tell(&find);
    app.tell("type 'line 7.'");
    count(&mut app, "1/2");
    fs::write(&file, fill(200_000)).unwrap();
    app.until(EDITOR, |e| !e.is_null());
    count(&mut app, "1/1");
    app.until(field, |e| e["focused"] == true);
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}

/// The app finds this one before the browser. It writes each address it gets in the file it returns.
#[cfg(target_os = "linux")]
fn fake_browser(command: &mut Command, home: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    let (program, opened) = (home.join("xdg-open"), home.join("opened"));
    let script = format!("#!/bin/sh\necho \"$1\" >> '{}'\n", opened.display());
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var("PATH").unwrap();
    command.env("PATH", format!("{}:{path}", home.display()));
    opened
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
         [to-code](docs/code.rs) [to-outside](../outside.svg) <a href='file:///etc/hosts'>to-page</a> \
         [to-web](HTTPS://example.com/é)\n\n\
         ![one](docs/tall%20image.svg) ![two](../outside.svg) ![three](missing.png)\n\n\
         ![four](http://example.com/a.svg)\n\n{fill}## Part\n\n{fill}## Part\n\n{fill}"
    );
    let other = format!("# Other\n\n[back](../start.md)\n\n{fill}## Last part\n\n{fill}");
    fs::write(project.join("start.md"), &start).unwrap();
    fs::write(project.join("docs/other.md"), other).unwrap();
    fs::write(project.join("docs/code.rs"), "fn main() {}\n").unwrap();
    let before: Vec<_> = snapshot(&dir.0).into_keys().collect();

    let mut command = Command::new(APP);
    command.arg(project.join("start.md"));
    set_home(&mut command, &home.0);
    #[cfg(target_os = "linux")]
    let opened = fake_browser(&mut command, &home.0);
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
    let [part, other, code, outside, page] = [1, 2, 3, 4, 5];
    // These do not open, and their address shows.
    let count = tabs(&mut app);
    for (link, address) in [(outside, "../outside.svg"), (page, "file:///etc/hosts")] {
        follow(&mut app, "start.md", link);
        let notice = format!("This link does not open: {address}");
        app.until("find role:group", |e| e["label"] == notice.as_str());
        assert_eq!(tabs(&mut app), count);
        until_page(&mut app, |now, _| now == 0.);
    }
    if let Some(picture) = std::env::var_os("NOTICE_PICTURE") {
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    // On Windows, the window has a button with the same name.
    app.tell("click role:button label:Close within=not-opened");
    app.until("find role:group", Value::is_null);
    // The keyboard goes back to the document.
    app.tell("key down");
    until_page(&mut app, |now, _| now > 0.);
    // On the other systems this would open the browser of who runs the test.
    #[cfg(target_os = "linux")]
    {
        assert!(!opened.exists(), "something opened before the click");
        follow(&mut app, "start.md", page + 1);
        for _ in 0..50 {
            app.tell("wait 100");
            if opened.exists() {
                break;
            }
        }
        let opened = fs::read_to_string(&opened).unwrap();
        assert_eq!(opened, "https://example.com/%C3%A9\n");
        assert_eq!(app.tell("find role:group")["count"], 0);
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

/// A site that never answers. Returns its address, and how many times someone connected to it.
fn silent_site() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("https://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    std::thread::spawn(move || {
        // Dropping the connection makes the app go on to the next image.
        for _connection in listener.incoming() {
            seen.fetch_add(1, SeqCst);
        }
    });
    (address, count)
}

#[test]
fn remote_images_load_only_after_the_click() {
    let dir = TempDir::new("remote");
    let home = TempDir::new("remote-home");
    let [(one, to_one), (two, to_two)] = [silent_site(), silent_site()];
    let fill = "Text.\n\n".repeat(200);
    let images: String = (0..6).map(|n| format!("![{n}]({one}/{n}.png) ")).collect();
    let text = format!(
        "# One\n\n{images}\n\n<img src='{one}/html.png'>\n\n{fill}![last]({one}/last.png)\n"
    );
    fs::write(dir.0.join("one.md"), text).unwrap();
    fs::write(
        dir.0.join("two.md"),
        format!("# Two\n\n![image]({two}/a.png)\n"),
    )
    .unwrap();
    // Without encryption, it never loads.
    let old = one.replace("https", "http");
    fs::write(
        dir.0.join("old.md"),
        format!("# Old\n\n![image]({old}/a.png)\n"),
    )
    .unwrap();
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(&dir.0);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 600");
    let notice = "find role:group";
    let open = |app: &mut App, name: &str| {
        let row = format!("role:treeitem label:{name}");
        app.until(&format!("find {row}"), |e| !e.is_null());
        app.double_click(&row);
        app.until(&format!("find role:tab label:{name}"), |e| {
            e["selected"] == true
        });
        until_page(app, |_, _| true);
    };
    let site = "such as 127.0.0.1. Whoever hosts them will see your IP address.";
    for name in ["two.md", "one.md"] {
        open(&mut app, name);
        app.until(notice, |e| {
            e["label"].as_str().is_some_and(|l| l.ends_with(site))
        });
    }
    if let Some(picture) = std::env::var_os("REMOTE_PICTURE") {
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    app.tell("click role:document");
    app.tell("key end");
    until_page(&mut app, |now, end| now == end && end > 0.);
    app.tell("key home");
    app.tell("wait 1000");
    assert_eq!((to_one.load(SeqCst), to_two.load(SeqCst)), (0, 0));

    // The button comes right before the document.
    app.tell("click role:document");
    app.tell("key shift-tab enter");
    app.until(notice, Value::is_null);
    let until_count = |app: &mut App, wanted: usize| {
        for _ in 0..100 {
            if to_one.load(SeqCst) >= wanted {
                break;
            }
            app.tell("wait 100");
        }
        app.tell("wait 300");
        assert_eq!(to_one.load(SeqCst), wanted);
    };
    // The ones on the screen, and the last one when the page gets there.
    until_count(&mut app, 7);
    // The keyboard is in the document. The last image changes the height of its line when it does not load.
    app.tell("key end");
    until_page(&mut app, |now, end| now > end - 100. && end > 1_000.);
    until_count(&mut app, 8);

    // The choice was only for that tab, and ends with it.
    open(&mut app, "two.md");
    app.until(notice, |e| !e.is_null());
    open(&mut app, "old.md");
    app.tell("wait 500");
    assert_eq!(app.tell(notice)["count"], 0);
    app.tell("click role:tab label:one.md");
    until_page(&mut app, |_, _| true);
    app.tell(&format!("key {KEY}-w"));
    open(&mut app, "one.md");
    app.until(notice, |e| !e.is_null());
    app.tell("wait 500");
    assert_eq!((to_one.load(SeqCst), to_two.load(SeqCst)), (8, 0));
    assert_eq!(before, snapshot(&dir.0));
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}

#[test]
fn a_document_follows_its_settings() {
    let dir = TempDir::new("document-settings");
    let home = TempDir::new("document-settings-home");
    // One line of the page, or two in a font with the same width for every letter.
    let line = "Little lines fill the title of this file until it is still a bit less than its limit, line by line.";
    let text = format!("{line}\n\n").repeat(300);
    for name in ["one.md", "two.md"] {
        fs::write(dir.0.join(name), &text).unwrap();
    }
    let mut command = Command::new(APP);
    command.arg(&dir.0);
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 600");
    let open = |app: &mut App, name: &str| {
        app.until(&format!("find role:treeitem label:{name}"), |e| {
            !e.is_null()
        });
        app.double_click(&format!("role:treeitem label:{name}"));
    };
    open(&mut app, "one.md");
    until_page(&mut app, |_, end| end > 5_000.);
    // Clicking the choice that already shows is a choice too.
    app.tell(&format!("click {READING}"));
    open(&mut app, "two.md");
    let (_, end) = until_page(&mut app, |_, end| end > 5_000.);
    app.tell("click role:document");

    let set = |app: &mut App, to: &str| {
        app.tell(&format!("key {KEY}-,"));
        app.until("find role:treeitem label:Reading", |e| !e.is_null());
        app.tell("click role:treeitem label:Reading");
        let option = format!("role:tab label:{to}");
        app.until(&format!("find {option}"), |e| e["selected"] == false);
        app.tell(&format!("click {option}"));
        app.until(&format!("find {option}"), |e| e["selected"] == true);
        app.tell("key escape");
    };
    // The tab without a choice changes, and the keyboard is in what took the place of the document.
    set(&mut app, "Source");
    let source = app.until(EDITOR, |e| e["value"] == text.as_str());
    assert_eq!(source["focused"], true);
    app.tell("click role:tab label:one.md");
    until_page(&mut app, |now, _| now == 0.);
    app.tell("click role:tab label:two.md");
    app.until(EDITOR, |e| !e.is_null());
    app.tell("click role:multilinetextinput");
    set(&mut app, "Reading");
    until_page(&mut app, |now, _| now == 0.);
    app.tell("key pagedown");
    until_page(&mut app, |now, _| now > 100.);

    // A font that every computer of the tests has, with another width of the letters.
    let name = match std::env::consts::OS {
        "linux" => "DejaVu Sans Mono",
        _ => "Courier New",
    };
    app.tell(&format!("key {KEY}-,"));
    app.tell("click role:treeitem label:Appearance");
    app.until("find role:textinput label:'Document font'", |e| {
        !e.is_null()
    });
    app.tell("click role:textinput label:'Document font'");
    app.tell(&format!("type '{name}'"));
    app.until("find role:textinput label:'Document font'", |e| {
        e["value"] == name
    });
    if let Some(picture) = std::env::var_os("FONT_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    app.tell("key escape");
    until_page(&mut app, |_, now_end| now_end > end * 1.2);
    if let Some(picture) = std::env::var_os("DOCUMENT_PICTURE") {
        app.tell("wait 300");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}

#[test]
fn hostile_documents_run_nothing_and_do_not_end_the_app() {
    let dir = TempDir::new("hostile");
    let home = TempDir::new("hostile-home");
    let project = common::build(&dir.0);
    let links = [
        "javascript:alert(1)",
        "data:text/html,x",
        "FILE:///etc/hosts",
        "../outside/secret.txt",
        "%2e%2e/outside/secret.txt",
        "//192.0.2.1/share/a.md",
        r"\\192.0.2.1\share\a.md",
        "C:/Windows/win.ini",
        "ms-settings:about",
        "https:",
    ];
    let link = |address: &str| format!("- [open](<{}>)\n", address.replace('\\', r"\\"));
    // With a page to move, the test knows when the links are there.
    let list = links.map(link).concat() + "\n" + &"Text.\n\n".repeat(60);
    // As deep as a document may be, in each of the ways.
    let deep = format!(
        "{}a\n\n{}a\n\n{}a\n\n{}\n",
        "> ".repeat(23),
        "- ".repeat(11),
        "<div>".repeat(23),
        "*a **b ".repeat(5) + &"c** d* ".repeat(5),
    );
    fs::write(project.join("links.md"), &list).unwrap();
    fs::write(
        project.join("scripts.md"),
        format!(
            "{}\n{deep}",
            fs::read_to_string(project.join("README.md")).unwrap()
        ),
    )
    .unwrap();
    let documents = hostile_documents();
    let before = snapshot(&dir.0);

    let mut command = Command::new(APP);
    command.arg(project.join("scripts.md"));
    set_home(&mut command, &home.0);
    #[cfg(target_os = "linux")]
    let opened = fake_browser(&mut command, &home.0);
    let mut app = App::start(command);
    app.tell("wait 500");
    app.tell("resize 1000 900");
    until_page(&mut app, |now, _| now == 0.);
    if let Some(picture) = std::env::var_os("HOSTILE_PICTURE") {
        app.tell("wait 500");
        app.tell(&format!("screenshot '{}'", picture.display()));
    }
    app.tell("key end");
    until_page(&mut app, |now, end| now == end);

    let open = |app: &mut App, name: &str| {
        app.tell(&format!("key {KEY}-p"));
        app.until("find role:listboxoption", |e| !e.is_null());
        app.tell(&format!("type '{name}'"));
        app.until("find role:listboxoption", |e| {
            e["label"]
                .as_str()
                .is_some_and(|label| label.rsplit('/').next() == Some(name))
        });
        app.tell("key enter");
    };
    open(&mut app, "links.md");
    app.until("find role:tab label:links.md", |e| !e.is_null());
    // Right after the dialog closes, a key may still go somewhere else in the window.
    app.tell("wait 500");
    let tabs = app.tell("find role:tab")["count"].clone();
    for (ix, address) in links.iter().enumerate() {
        app.tell("click role:tab label:links.md");
        until_page(&mut app, |_, end| end > 0.);
        app.tell(&format!("key home{} enter", " tab".repeat(ix + 1)));
        let notice = format!("This link does not open: {address}");
        app.until("find role:group", |e| e["label"] == notice.as_str());
        let found = app.tell("find role:tab");
        assert_eq!(found["count"], tabs, "{address}: {found}");
    }
    for (name, text) in &documents {
        open(&mut app, name);
        app.until(EDITOR, |e| e["value"] == text.as_str());
        assert_eq!(app.tell(DOCUMENT)["count"], 0, "{name}");
        assert_eq!(app.tell(&format!("find {READING}"))["count"], 0, "{name}");
    }
    assert_eq!(before, snapshot(&dir.0));
    #[cfg(target_os = "linux")]
    assert!(!opened.exists());
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
}
