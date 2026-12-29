//! Runs the `readtree` command as a terminal does, with the window closed and open (docs/spec.md, P7).
//!
//! `cargo test --features driver --test terminal`.

#[path = "../../core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;
mod driver;

use common::{TempDir, snapshot};
use driver::{APP, App, KEY, set_home};
use serde_json::Value;
use std::fs::{self, File};
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const COMMAND: &str = env!("CARGO_BIN_EXE_readtree");

/// What the command prints, and if it succeeds.
fn run(folder: &Path, home: &Path, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(COMMAND);
    command.args(args).current_dir(folder);
    set_home(&mut command, home);
    // The app ends when the input of the driver does. The command gives it none.
    command.env("GPUI_KIT_DRIVER", "stdin");
    // A file, because the app may keep a pipe open on Windows.
    let printed = home.join("printed.txt");
    command.stdout(File::create(&printed).unwrap());
    command.stderr(File::options().append(true).open(&printed).unwrap());
    let start = Instant::now();
    let done = command.status().unwrap().success();
    assert!(start.elapsed() < Duration::from_secs(5), "{args:?}");
    (done, fs::read_to_string(printed).unwrap())
}

#[test]
fn the_command_opens_in_the_window_that_is_open() {
    let dir = TempDir::new("terminal");
    let home = TempDir::new("terminal-home");
    let folder = |name: &str| dir.0.join(name);
    for (project, file) in [("one", "a.txt"), ("two", "b.txt"), ("my repo/src", "c.txt")] {
        fs::create_dir_all(folder(project)).unwrap();
        fs::write(folder(project).join(file), file).unwrap();
    }
    fs::create_dir(folder("my repo/.git")).unwrap();
    fs::write(folder("my repo/.git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let before = snapshot(&dir.0);
    let ok = (true, String::new());

    let mut command = Command::new(APP);
    command.arg(folder("one"));
    set_home(&mut command, &home.0);
    let mut app = App::start(command);
    let editor = "find role:multilinetextinput";
    let button = |label: &str| format!("find role:button label:'{label}'");
    let file = |name: &str| format!("find role:treeitem label:{name}");
    app.until(&file("a.txt"), |e| !e.is_null());

    // The current folder opens next to the other one, and any dialog closes.
    app.tell(&format!("key {KEY}-p"));
    app.until("find role:listboxoption", |e| !e.is_null());
    assert_eq!(run(&folder("two"), &home.0, &["."]), ok);
    app.until(&file("b.txt"), |e| !e.is_null());
    app.until("find role:listboxoption", Value::is_null);
    assert_eq!(app.tell("find role:tree")["elements"][0]["focused"], true);
    assert_eq!(app.tell(&button("one"))["count"], 1);
    // One that is already open keeps its place.
    assert_eq!(run(&dir.0, &home.0, &["two", "one"]), ok);
    app.until(&file("a.txt"), |e| !e.is_null());
    assert_eq!(app.tell(&button("one"))["count"], 1);
    assert_eq!(app.tell(&button("two"))["count"], 1);
    // A file opens in its repository.
    assert_eq!(run(&folder("my repo"), &home.0, &["src/c.txt"]), ok);
    app.until(editor, |e| e["value"] == "c.txt" && e["focused"] == true);
    assert_eq!(app.tell(&button("my repo"))["count"], 1);
    // The line reaches the window too, and what the person types shows the place of the cursor.
    assert_eq!(run(&folder("my repo"), &home.0, &["src/c.txt:1:3"]), ok);
    app.tell("wait 1000");
    app.tell(&format!("key {KEY}-e"));
    app.tell("wait 500");
    app.tell("type X");
    app.until(editor, |e| e["value"] == "c.Xtxt");
    app.tell(&format!("key {KEY}-z"));
    app.until(editor, |e| e["value"] == "c.txt");
    app.tell(&format!("key {KEY}-e"));
    // With nothing to open, what is on the screen stays.
    assert_eq!(run(&dir.0, &home.0, &[]), ok);
    app.tell("wait 1000");
    app.until(editor, |e| e["value"] == "c.txt");

    // One path that does not exist stops all of them.
    let (done, printed) = run(&dir.0, &home.0, &["two", "none"]);
    assert!(!done);
    assert!(printed.starts_with("readtree: none: "), "{printed}");
    // Only a file has lines.
    let (done, printed) = run(&dir.0, &home.0, &["two:3"]);
    assert!(!done);
    assert!(printed.starts_with("readtree: two:3: "), "{printed}");
    app.tell("wait 1000");
    app.until(editor, |e| e["value"] == "c.txt");
    let left = || {
        let items = fs::read_dir(config(&home.0)).unwrap();
        let names = items.map(|i| i.unwrap().file_name().into_string().unwrap());
        names.filter(|n| n.starts_with("open-")).count()
    };
    assert_eq!(left(), 0);
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());

    // Without a window, the command starts the app. It goes away by itself, see `run`.
    let session = config(&home.0).join("session.txt");
    fs::remove_file(&session).unwrap();
    assert_eq!(run(&dir.0, &home.0, &["two"]), ok);
    let lock = File::options()
        .write(true)
        .open(config(&home.0).join("open.lock"));
    let lock = lock.unwrap();
    let ended = || fs::read_to_string(&session).is_ok_and(|s| s.contains("two"));
    let start = Instant::now();
    while !(ended() && lock.try_lock().is_ok()) {
        let time = start.elapsed();
        assert!(time < Duration::from_secs(20), "it did not start and end");
        sleep(Duration::from_millis(100));
    }
    assert_eq!(before, snapshot(&dir.0));
}

/// Where the app keeps its own files, with `set_home`.
fn config(home: &Path) -> std::path::PathBuf {
    match cfg!(target_os = "macos") {
        true => home.join("Library/Application Support/readtree"),
        false => home.join("readtree"),
    }
}
