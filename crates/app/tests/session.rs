//! Uses the real app from the keyboard on a project full of traps, and checks that nothing in the
//! project changed and that nothing reached the network (docs/spec.md, section 5).
//!
//! `cargo test --features driver --test session`. On Linux it needs a display and `strace`.
//! With `SESSION_PICTURE` set to a `.png` path, it saves a picture of the window. On Linux that needs
//! `import`, from ImageMagick.

#[path = "../../core/tests/common/mod.rs"]
mod common;
mod driver;

use common::{TempDir, build, git, snapshot};
use driver::{APP, App, BACK, FORWARD, KEY, set_home, settings_file};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Writes a line to a file for each connection it sees.
struct Watch {
    log: std::path::PathBuf,
    polling: Option<Child>,
}

impl Watch {
    /// The command that runs `program`, and the watch over it.
    fn over(program: &str, log: &Path) -> (Command, Self) {
        let mut watch = Self {
            log: log.into(),
            polling: None,
        };
        if cfg!(target_os = "linux") {
            // Sees every call, however short.
            let mut strace = Command::new("strace");
            strace.args([
                "-f",
                "-qq",
                "-e",
                "trace=connect,sendto,sendmsg,sendmmsg",
                "-o",
            ]);
            strace.arg(log).arg(program);
            return (strace, watch);
        }
        // Looks several times per second, so a very short connection could be missed. It starts before
        // the program. The names are the ones of the app and of this test, which makes a connection too.
        let mut poll = if cfg!(windows) {
            let mut c = Command::new("powershell");
            // Windows itself connects to shared folders, so the address counts for any process.
            c.args(["-NoProfile", "-Command", &format!(
                "while ($true) {{ $ids = (Get-Process readtree*, session-* -ErrorAction SilentlyContinue).Id; \
                 Get-NetTCPConnection -ErrorAction SilentlyContinue | \
                 Where-Object {{ $_.OwningProcess -in $ids -or $_.RemoteAddress -eq '{}' }} | \
                 ForEach-Object {{ \"tcp $($_.OwningProcess) $($_.RemoteAddress):$($_.RemotePort)\" }}; \
                 Get-NetUDPEndpoint -ErrorAction SilentlyContinue | \
                 Where-Object {{ $_.OwningProcess -in $ids }} | \
                 ForEach-Object {{ \"udp $($_.OwningProcess) $($_.LocalPort)\" }}; \
                 Start-Sleep -Milliseconds 100 }}", common::OTHER_COMPUTER)]);
            c
        } else {
            let mut c = Command::new("sh");
            c.args(["-c", "while :; do lsof -nP -a -i -c readtree -c session- | grep -v ^COMMAND; sleep 0.1; done"]);
            c
        };
        poll.stdout(File::create(log).unwrap())
            .stderr(Stdio::null());
        watch.polling = Some(poll.spawn().unwrap());
        (Command::new(program), watch)
    }
    fn seen(&self) -> Vec<String> {
        let log = fs::read_to_string(&self.log).unwrap_or_default();
        let internet = |l: &&str| !cfg!(target_os = "linux") || l.contains("AF_INET");
        log.lines().filter(internet).map(String::from).collect()
    }
    /// An empty list only means something if the same watch does see a connection.
    fn check_that_it_works(&self) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        if cfg!(target_os = "linux") {
            let connect = format!("exec 3<>/dev/tcp/127.0.0.1/{}", address.port());
            let (mut bash, watch) = Self::over("bash", &self.log.with_extension("control"));
            assert!(bash.args(["-c", &connect]).status().unwrap().success());
            assert!(!watch.seen().is_empty(), "strace did not see a connection");
            return;
        }
        let _connection = std::net::TcpStream::connect(address).unwrap();
        for _ in 0..300 {
            if !self.seen().is_empty() {
                return;
            }
            sleep(Duration::from_millis(100));
        }
        panic!("the watch did not see a connection");
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        if let Some(polling) = &mut self.polling {
            let _ = polling.kill();
            let _ = polling.wait();
        }
    }
}

fn time_to_resize(app: &mut App) -> Duration {
    let start = Instant::now();
    for step in 1..=10 {
        app.tell(&format!("resize {} 500", 900 + step * 10));
        app.tell("wait 10");
    }
    start.elapsed()
}

#[test]
fn a_session_changes_nothing_and_connects_to_nothing() {
    let dir = TempDir::new("session");
    let project = build(&dir.0);
    // Two tags to compare. The second one is of a commit that no branch has, which moves `main.rs`.
    git(&project, &["tag", "v1"]);
    let moved = ["commit-tree", "-p", "HEAD", "-m", "moved", "HEAD:src"];
    let moved = String::from_utf8(git(&project, &moved)).unwrap();
    git(&project, &["tag", "-a", "-m", "Two", "v2", moved.trim()]);
    // Two more commits of a file, which ends as it was. The repository asks to ignore the last one, and to
    // read a list in the other computer.
    let oldest = git(&project, &["rev-parse", "--short=7", "HEAD"]);
    let oldest = String::from_utf8(oldest).unwrap();
    let last = "src/deep/er/last.txt";
    for (text, message) in [("  last\n", "spaces"), ("last\n", "ignored")] {
        fs::write(project.join(last), text).unwrap();
        git(&project, &["commit", "-q", "-m", message, "--", last]);
    }
    let ignored = git(&project, &["rev-parse", "HEAD"]);
    fs::write(project.join(".git-blame-ignore-revs"), ignored).unwrap();
    let list = format!("//{}/share/commits", common::OTHER_COMPUTER);
    git(&project, &["config", "blame.ignoreRevsFile", &list]);
    let logs = TempDir::new("session-log");
    let before = snapshot(&dir.0);
    let home = TempDir::new("session-home");
    let with_home = |command: &mut Command| set_home(command, &home.0);
    let settings = settings_file(&home.0);

    let (mut command, watch) = Watch::over(APP, &logs.0.join("connections.txt"));
    command.arg(&project);
    with_home(&mut command);
    let mut app = App::start(command);
    app.tell("wait 1000");
    // The size of a small screen, so that every computer shows the same rows.
    app.tell("resize 1000 500");
    // One row for each file and folder, without `.git`. Enter expands a folder and opens a file.
    let shown = |p: &&std::path::PathBuf| {
        p.strip_prefix(&project)
            .is_ok_and(|r| !r.as_os_str().is_empty() && r.iter().all(|name| name != ".git"))
    };
    let rows = before.keys().filter(shown).count();
    // Windows has the fewest: the fixture has 43 that every system can create.
    assert!(rows >= 43, "{rows}");
    for _ in 0..rows {
        app.tell("key down enter");
        app.tell("wait 100");
    }
    // Only the rows on the screen can be found, so it goes back to the first one.
    for _ in 1..rows {
        app.tell("key up");
    }
    app.tell("wait 200");
    // This row was reached from the keyboard, inside a folder that had to be expanded.
    let last = app.tell("find role:treeitem label:last.txt");
    assert_eq!(last["count"], 1, "{last}");
    // `traps` is open and pushes `main.rs` off a small screen, so this closes it.
    app.tell("click role:treeitem label:traps");
    app.tell("wait 200");
    app.tell("click role:treeitem label:main.rs");
    app.tell("wait 500");
    let editor = app.tell("find role:multilinetextinput");
    assert_eq!(
        editor["elements"][0]["value"],
        "fn main() {\n    println!(\"changed\");\n}\n"
    );
    // Typing in the editor changes nothing, and Tab leaves it.
    app.tell("key tab x enter backspace");
    let editor = app.tell("find role:multilinetextinput");
    assert_eq!(editor["elements"][0]["focused"], true);
    assert_eq!(
        editor["elements"][0]["value"],
        "fn main() {\n    println!(\"changed\");\n}\n"
    );
    // Before the editor come the tabs of the files, where only the current one stops, the path, History, Blame, and View
    // changes, because this file changed after the commit. After it come the fold button of the current line, the
    // one of the footer that allows the editing, the seven buttons of the top bar (the one to go forward has nowhere to go), the three of the sidebar, the divider, the tabs of the side panel and the
    // tree.
    app.until("find role:button label:'View changes'", |e| !e.is_null());
    // The commit of each line comes and goes, and the keyboard stays in the text.
    app.tell("click role:button label:Blame");
    let line = "find role:group id:line-commit";
    let starts = |text: &'static str| {
        move |e: &Value| e["label"].as_str().is_some_and(|l| l.starts_with(text))
    };
    app.until(line, starts("first · t · "));
    app.tell("key down");
    app.until(line, starts("Not committed yet"));
    app.tell("click role:button label:Blame");
    app.until(line, Value::is_null);
    // The buttons that go away from the file and come back, and the path, which goes to the clipboard.
    let file = "role:button label:src/main.rs";
    app.until(&format!("find {file}"), |e| !e.is_null());
    app.tell("click role:button label:'Go back'");
    app.until(&format!("find {file}"), Value::is_null);
    app.tell("click role:button label:'Go forward'");
    app.until(&format!("find {file}"), |e| !e.is_null());
    app.tell(&format!("click {file}"));
    app.until("find role:status id:notice", |e| {
        e["label"] == "Copied: src/main.rs"
    });
    for keys in [
        "key shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab",
        "key tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab tab",
    ] {
        app.tell(keys);
        assert_eq!(
            app.tell("find role:tree")["elements"][0]["focused"],
            true,
            "{keys}"
        );
    }
    let key = KEY;
    let go_to_main = |app: &mut App| {
        app.tell(&format!("key {key}-p"));
        app.tell("wait 1000");
        app.tell("type src/main.rs");
        app.tell("wait 200");
        app.tell("key enter");
        app.until("find role:treeitem label:main.rs", |e| {
            e["selected"] == true
        });
        app.tell("wait 500");
    };
    // The arrows move the divider, which comes before the tabs, and stop at the smallest width.
    let width = |e: &Value| e["bounds"]["width"].as_f64().unwrap();
    let normal = width(&app.tell("find role:tree")["elements"][0]);
    app.tell("key shift-tab shift-tab right");
    app.until("find role:tree", |e| width(e) == normal + 20.);
    app.tell("key left left left left left left left left left left");
    app.until("find role:tree", |e| (134. ..=144.).contains(&width(e)));
    app.tell("key right right right right right right right tab tab");
    let tree = app.until("find role:tree", |e| width(e) >= normal - 1.);
    assert_eq!(tree["focused"], true);
    // Hiding the side panel moves the keyboard to the file, or the second shortcut would not work.
    app.tell(&format!("key {key}-b"));
    app.until("find role:tree", Value::is_null);
    let editor = app.tell("find role:multilinetextinput");
    assert_eq!(editor["elements"][0]["focused"], true);
    app.tell(&format!("key {key}-b"));
    app.until("find role:tree", |e| !e.is_null());
    // The line numbers grow with the text and push the fold button. The size stops at 13 and at 20. These
    // quick clicks are also double ones, which would maximize the window from an empty part of the bar.
    let fold = "find role:button label:Fold";
    let left = |e: &Value| e["bounds"]["x"].as_f64();
    let normal = app.until(fold, |e| !e.is_null());
    for _ in 0..8 {
        app.tell("click role:button label:A+");
    }
    app.until(fold, |e| left(e) > left(&normal));
    for _ in 0..7 {
        app.tell("click role:button label:A−");
    }
    app.until(fold, |e| !e.is_null() && left(e) < left(&normal));
    app.tell("click role:button label:A+");
    app.until(fold, |e| left(e) == left(&normal));
    // The first theme is the one of the system, which may be any of the two. The third click goes back to it.
    let light = "role:button label:'Use light theme'";
    let dark = "role:button label:'Use dark theme'";
    let system = "role:button label:'Use system theme'";
    let is_dark = app.tell(&format!("find {light}"))["count"] == 1;
    let (first, second, chosen) = if is_dark {
        (light, dark, "light")
    } else {
        (dark, light, "dark")
    };
    for (now, next) in [
        (first, second),
        (second, system),
        (system, first),
        (first, second),
    ] {
        app.tell(&format!("click {now}"));
        app.until(&format!("find {next}"), |e| !e.is_null());
    }
    // From the tree, go to a file by its name. The keyboard goes with it.
    app.tell("click role:treeitem label:main.rs");
    app.tell(&format!("key {key}-p"));
    app.tell("wait 1000");
    app.tell("type 'er/LAST:1'");
    app.tell("wait 200");
    app.tell("key enter");
    app.tell("wait 500");
    let editor = app.tell("find role:multilinetextinput");
    assert_eq!(editor["elements"][0]["value"], "last\n");
    assert_eq!(editor["elements"][0]["focused"], true);
    // Copy its path, go back to the file of before, and forward again.
    app.tell(&format!("key {key}-shift-l"));
    app.until("find role:status id:notice", |e| {
        e["label"] == "Copied: src/deep/er/last.txt:1"
    });
    app.tell(&format!("key {BACK}"));
    app.until("find role:multilinetextinput", |e| {
        e["value"]
            .as_str()
            .is_some_and(|v| v.starts_with("fn main"))
    });
    app.tell(&format!("key {FORWARD}"));
    app.until("find role:multilinetextinput", |e| {
        e["value"] == "last\n" && e["focused"] == true
    });
    // Its line is not of the commit to ignore. The version from before is the one of the first commit.
    app.tell("click role:button label:Blame");
    app.until(line, |e| {
        e["label"].as_str().is_some_and(|l| {
            l.starts_with("spaces · t · ") && l.ends_with("Could not read the commits to ignore")
        })
    });
    app.tell("click role:button label:'Blame before'");
    let old = format!("find role:tab label:'last.txt at {}'", oldest.trim());
    app.until(&old, |e| e["selected"] == true);
    app.until(line, starts("first · t · "));
    let whole = git(&project, &["rev-parse", oldest.trim()]);
    let copied = format!("Copied: {}", String::from_utf8(whole).unwrap().trim());
    app.tell(&format!(
        "click role:button label:'Copy the hash {}'",
        oldest.trim()
    ));
    app.until("find role:status id:notice", |e| e["label"] == *copied);
    app.tell(&format!("key {BACK}"));
    app.until("find role:tab label:last.txt", |e| e["selected"] == true);
    app.tell("click role:button label:Blame");
    app.until(line, Value::is_null);
    app.tell(&format!("key {key}-f"));
    app.tell("wait 200");
    app.tell("type 'AS'");
    app.tell("wait 200");
    let count = app.tell("find role:label");
    assert_eq!(count["elements"][0]["value"], "1/1", "{count}");
    app.tell("key escape");
    app.tell("wait 200");
    assert_eq!(app.tell("find role:label")["count"], 0);
    app.tell("key tab");
    if let Ok(picture) = std::env::var("SESSION_PICTURE") {
        if cfg!(target_os = "linux") {
            // GPUI cannot save its own picture on Linux, so this takes one of the whole screen.
            let mut import = Command::new("import");
            assert!(
                import
                    .args(["-window", "root", &picture])
                    .status()
                    .unwrap()
                    .success()
            );
        } else {
            app.tell(&format!("screenshot '{picture}'"));
        }
    }

    // An SVG asks for a file outside and one in the other computer, and only its own shape shows (C12).
    app.tell(&format!("key {key}-p"));
    app.tell("wait 1000");
    app.tell("type traps.svg");
    app.tell("wait 200");
    app.tell("key enter");
    app.until("find role:tab label:traps.svg", |e| e["selected"] == true);
    app.tell("wait 500");
    app.tell("click role:tab label:Image");
    app.until("find id:image", |e| !e.is_null());

    // Finding in a document looks in the text as it shows, without the marks of the source.
    app.tell(&format!("key {key}-p"));
    app.tell("wait 1000");
    app.tell("type README.md");
    app.tell("wait 200");
    app.tell("key enter");
    app.until("find id:document", |e| !e.is_null());
    app.tell(&format!("key {key}-f"));
    app.until("find role:textinput label:'Find in file'", |e| {
        e["focused"] == true
    });
    app.tell("type '# Hello'");
    app.until("find role:label", |e| e["value"] == "0/0");
    app.tell(&format!("key {key}-a"));
    app.tell("type HELLO");
    app.until("find role:label", |e| e["value"] == "1/1");
    app.tell("key escape");
    app.until("find role:label", Value::is_null);

    // Search the project. The keyboard goes from the term to the results and stays there.
    app.tell(&format!("key {key}-shift-f"));
    app.tell("type 'PRINTLN'");
    app.until("find role:listitem", |e| {
        e["label"] == "src/main.rs:2 println!(\"changed\");"
    });
    // After the three options of the search and the field of the files.
    app.tell("key tab tab tab tab tab down enter");
    let editor = "find role:multilinetextinput";
    app.until(editor, |e| {
        e["value"]
            .as_str()
            .is_some_and(|v| v.starts_with("fn main"))
    });
    // Finding in the file starts with what is selected, which is the result, as it is in the file.
    app.tell("wait 500");
    app.tell(&format!("key {key}-f"));
    app.until("find role:label", |e| e["value"] == "1/1");
    // The first two fields are the ones of the project search.
    let field = app.tell("find role:textinput");
    assert_eq!(field["elements"][2]["value"], "println", "{field}");
    app.tell("key escape");
    // Only in some files, in any case (C11).
    let files = "role:textinput label:'Only in files with these words in the path'";
    app.tell(&format!("click {files}"));
    app.tell("type 'MAIN .md'");
    app.until("find role:listitem", Value::is_null);
    app.tell("key backspace backspace backspace");
    app.until("find role:listitem", |e| !e.is_null());
    // The button that matches the case comes after the term, and searches again.
    app.tell(&format!("key {key}-shift-f"));
    app.tell("key tab space");
    app.until("find role:listitem", Value::is_null);
    // The changes of the repository, with its traps. `main.rs` changed after the commit.
    app.tell("click role:tab label:Changes");
    app.until("find role:listitem", |e| {
        e["label"] == "Unstaged: .git-blame-ignore-revs, Untracked"
    });
    app.tell("key tab up enter");
    app.tell("wait 500");
    app.tell("click role:tab label:History");
    app.until("find role:listitem", |e| !e.is_null());
    app.tell("click role:textinput label:'Find by message, author or hash'");
    app.tell("type FIRST");
    app.tell("wait 300");
    app.tell("key tab down");
    app.until("find role:group id:message", |e| e["label"] == "first");
    // A commit that changed only spaces, without them and with them again (G9).
    app.tell("click role:textinput label:'Find by message, author or hash'");
    app.tell(&format!("key {key}-a"));
    app.tell("type SPACES");
    app.tell("wait 300");
    app.tell("key tab down");
    app.until("find role:group id:message", |e| e["label"] == "spaces");
    let file = "role:listitem label:'src/deep/er/last.txt, Modified'";
    app.until(&format!("find {file}"), |e| !e.is_null());
    app.tell(&format!("click {file}"));
    let changed = "find role:group label:'1 line added, 1 removed'";
    app.until(changed, |e| !e.is_null());
    app.tell("click role:button label:'Ignore spaces'");
    app.until(changed, Value::is_null);
    let show = "role:button label:'Show these lines'";
    app.until(&format!("find {show}"), |e| !e.is_null());
    app.tell(&format!("click {show}"));
    app.until(changed, |e| !e.is_null());
    // Only the ones of a file, and back to all of them.
    app.tell("click role:tab label:Files");
    // The tree shows the file on the screen, which may be far from the last one.
    go_to_main(&mut app);
    app.tell("click role:button label:'History of this file'");
    app.until("find role:group id:history-file", |e| {
        e["label"] == "src/main.rs"
    });
    app.until("find role:listitem", |e| !e.is_null());
    app.tell("key down");
    app.until("find role:group id:message", |e| e["label"] == "first");
    // One of its commits has the file as it was.
    app.until("find role:listitem label:'src/main.rs, Added'", |e| {
        !e.is_null()
    });
    app.tell("click role:listitem label:'src/main.rs, Added'");
    app.until("find role:button label:'View version'", |e| !e.is_null());
    app.tell("click role:button label:'View version'");
    app.until(editor, |e| {
        let text = e["value"].as_str().unwrap_or_default();
        text.starts_with("fn main") && !text.contains("changed")
    });
    app.tell("click role:button label:'Show all the commits'");
    app.until("find role:group id:history-file", Value::is_null);
    // What one tag has that the other one does not.
    app.tell("click role:tab label:History");
    for tag in ["v2", "v1"] {
        app.tell("key tab enter");
        app.until(&format!("find role:listitem label:'{tag} (tag)'"), |e| {
            !e.is_null()
        });
        app.tell(&format!("type {tag}"));
        app.tell("wait 300");
        app.tell("key enter");
        app.tell("wait 300");
    }
    // The first commit, by its hash, takes the place of the tag that is at it.
    app.tell("key enter");
    app.tell(&format!("type {}", oldest.trim()));
    let by_hash = format!("find role:listitem label:'{} first'", oldest.trim());
    app.until(&by_hash, |e| !e.is_null());
    app.tell("wait 300");
    app.tell("key enter");
    app.until(&by_hash, Value::is_null);
    let deleted = "role:listitem label:'README.md, Deleted'";
    app.until(&format!("find {deleted}"), |e| !e.is_null());
    app.tell(&format!("click {deleted}"));
    let readme = fs::read_to_string(project.join("README.md")).unwrap();
    let lines = readme.lines().count();
    let changed = format!("find role:group label:'0 lines added, {lines} removed'");
    app.until(&changed, |e| !e.is_null());
    // Finding in the changes, with a regular expression.
    app.tell(&format!("key {key}-f"));
    app.tell("type '^# h.llo'");
    app.until("find role:label", |e| e["value"] == "0/0");
    app.tell("click role:button label:'Use a regular expression'");
    app.until("find role:label", |e| e["value"] == "1/1");
    app.tell("key escape");
    app.tell("click role:tab label:Files");
    go_to_main(&mut app);
    // A symbol of the file on the screen.
    app.tell(&format!("key {key}-p"));
    app.tell("wait 500");
    app.tell("type @MAIN");
    app.until("find label:'main, function, 1'", |e| !e.is_null());
    app.tell("wait 200");
    app.tell("key enter");
    app.until("find label:'main, function, 1'", Value::is_null);

    // Reading changed nothing. From here on, this test changes the project and the app follows.
    assert_eq!(before, snapshot(&dir.0));
    let main = project.join("src/main.rs");
    app.tell("click role:treeitem label:main.rs");
    let shown = app.until(editor, |e| {
        e["value"]
            .as_str()
            .is_some_and(|v| v.starts_with("fn main"))
    });
    // The person allows this file, edits it and saves it, and nothing else changes or appears.
    app.tell(&format!("key {key}-e"));
    app.until(editor, |e| e["focused"] == true);
    app.tell("wait 200");
    app.tell("key up up up home");
    app.tell("type '/'");
    app.until("find role:tab label:'main.rs, Not saved'", |e| !e.is_null());
    // Git knows nothing about these lines.
    app.until("find role:button label:Blame", |e| e["disabled"] == true);
    app.tell("wait 300");
    assert_eq!(before, snapshot(&dir.0));
    app.tell(&format!("key {key}-s"));
    app.until("find role:tab label:'main.rs, Editing'", |e| !e.is_null());
    app.tell("wait 300");
    let mut after = snapshot(&dir.0);
    assert_eq!(
        fs::read(&main).unwrap(),
        b"/fn main() {\n    println!(\"changed\");\n}\n"
    );
    let saved = after.insert(main.clone(), before[&main].clone());
    assert_ne!(saved, before.get(&main).cloned());
    assert_eq!(before, after);
    app.tell(&format!("key {key}-e"));
    app.until("find role:tab label:main.rs", |e| !e.is_null());
    fs::write(&main, "fn other() {}\n").unwrap();
    app.until(editor, |e| e["value"] == "fn other() {}\n");
    fs::write(project.join("src/a.rs"), "").unwrap();
    app.until("find role:treeitem label:a.rs", |e| !e.is_null());
    // The notice pushes the last content down. The driver does not see the notice itself.
    fs::remove_file(&main).unwrap();
    let top = |e: &Value| e["bounds"]["y"].as_f64();
    let kept = app.until(editor, |e| top(e) > top(&shown));
    assert_eq!(kept["value"], "fn other() {}\n");
    app.until("find role:treeitem label:main.rs", Value::is_null);
    fs::write(&main, "fn back() {}\n").unwrap();
    app.until(editor, |e| {
        e["value"] == "fn back() {}\n" && top(e) == top(&shown)
    });
    // The page stays in its place with another text size, even with many clicks before it is drawn.
    // Few lines come after it, because the old height of the text is what used to stop the page.
    // The only function has the only fold button. The result, 12 lines later, stops near the bottom.
    let lines = |n: usize| "const A: u8 = 1;\n".repeat(n);
    let long_text = format!(
        "{}fn f() {{\n    1;\n}}\n{}struct Result;\n{}",
        lines(300),
        lines(9),
        lines(8)
    );
    fs::write(&main, &long_text).unwrap();
    app.until(editor, |e| e["value"] == long_text.as_str());
    app.tell(&format!("key {key}-shift-f"));
    app.tell("key tab space shift-tab");
    app.tell(&format!("key {key}-a"));
    app.tell("type 'struct R'");
    app.until("find role:listitem", |e| {
        e["label"] == "src/main.rs:313 struct Result;"
    });
    app.tell("key tab tab tab tab tab down enter");
    app.tell("wait 500");
    let line = app.until(fold, |e| !e.is_null());
    for _ in 0..6 {
        app.tell("click role:button label:A+");
    }
    app.tell("wait 500");
    let larger = app.until(fold, |e| left(e) > left(&line));
    // Below the first line on the screen, everything moves by 30 / 21, the heights of a line.
    let [from, to] = [&line, &larger].map(|e| top(e).unwrap() - top(&shown).unwrap());
    assert!(to > from && to < from * 1.6, "{from} {to}");
    for _ in 0..6 {
        app.tell("click role:button label:A−");
    }
    app.until(fold, |e| top(e) == top(&line));
    app.tell("click role:tab label:Files");
    app.until("find role:treeitem label:main.rs", |e| !e.is_null());
    // A large file opens only after the button, which the keyboard reaches from the tree.
    let large = project.join("src/b.txt");
    fs::write(&large, "a line\n".repeat(8 * 1024 * 1024)).unwrap();
    app.until("find role:treeitem label:b.txt", |e| !e.is_null());
    app.tell("click role:treeitem label:b.txt");
    let button = "find role:button label:'Open anyway'";
    app.until(button, |e| !e.is_null());
    app.tell("key tab tab tab tab enter");
    app.until(button, Value::is_null);
    fs::write(&large, "small\n").unwrap();
    app.until(editor, |e| e["value"] == "small\n" && e["focused"] == true);
    // With wrapping on, each new size of the window takes about five times longer with a line this long.
    let small = time_to_resize(&mut app);
    fs::write(&large, "f(1); ".repeat(512 * 1024)).unwrap();
    // The editor does not tell the driver a text this large.
    app.until(editor, |e| e.is_object() && e["value"].is_null());
    let long = time_to_resize(&mut app);
    assert!(long < small * 3, "{long:?}, and {small:?} for a small file");
    let before = snapshot(&dir.0);
    // The app closes without asking, with text that was not saved, which goes to its own folder.
    app.double_click("role:treeitem label:main.rs");
    app.until(editor, |e| e["value"] == long_text.as_str());
    app.tell("wait 300");
    app.tell(&format!("key {key}-e"));
    app.until(editor, |e| e["focused"] == true);
    app.tell("wait 200");
    app.tell("type '/'");
    let unsaved = "find role:tab label:'main.rs, Not saved'";
    app.until(unsaved, |e| !e.is_null());
    // The app closes right after a change, and still saves it.
    app.tell("click role:button label:A+");
    app.tell("quit");
    let status = app.child.wait().unwrap();
    assert!(status.success(), "{status}");
    let saved = fs::read_to_string(&settings).unwrap();
    let start = format!("language = en\ntheme = {chosen}\ntext-size = 15\n");
    assert!(saved.starts_with(&start), "{saved}");

    assert_eq!(watch.seen(), Vec::<String>::new(), "connections");
    watch.check_that_it_works();
    assert_eq!(before, snapshot(&dir.0));

    // The theme is the same when the app opens again. An invalid value does not stop it.
    fs::write(&settings, saved.replace("15", "big")).unwrap();
    let mut command = Command::new(APP);
    with_home(&mut command);
    let mut app = App::start(command);
    app.until(&format!("find {second}"), |e| !e.is_null());
    // The text that was not saved is back, and what the person discards leaves nothing behind.
    app.until(unsaved, |e| !e.is_null());
    app.until(editor, |e| {
        e["value"].as_str().is_some_and(|v| v.contains('/'))
    });
    assert_eq!(before, snapshot(&dir.0));
    let drafts = settings.with_file_name("drafts");
    assert!(drafts.exists());
    app.tell(&format!("key {key}-w"));
    let discard = "find role:button label:Discard";
    app.until(discard, |e| !e.is_null());
    // It slides in.
    app.tell("wait 300");
    app.tell("click role:button label:Discard");
    app.until(discard, Value::is_null);
    app.until(unsaved, Value::is_null);
    for _ in 0..50 {
        if drafts.exists() {
            app.tell("wait 100");
        }
    }
    assert!(!drafts.exists());
    if cfg!(target_os = "macos") {
        // It closes before it answers.
        writeln!(app.stdin, "key cmd-q").unwrap();
    } else {
        app.tell("quit");
    }
    assert!(app.child.wait().unwrap().success());

    // After a folder that does not open, the keyboard reaches the button to choose another one.
    let mut command = Command::new(APP);
    command.arg(project.join("missing"));
    with_home(&mut command);
    let mut app = App::start(command);
    app.tell("wait 1000");
    // The project of before is in the sidebar again.
    app.tell("key tab tab tab tab tab tab tab");
    // The first one is in the sidebar.
    let open = app.tell("find role:button label:'Open project'");
    assert_eq!(open["elements"][1]["focused"], true, "{open}");
    // Coming back to a project changes nothing in it either.
    assert_eq!(before, snapshot(&dir.0));
}
