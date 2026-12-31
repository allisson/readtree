//! Opens every test repository in the real app, and one that names a program for everything. Nothing in
//! them changes, and no program runs (docs/spec.md, section 5).
//! One test in its own process, because it changes the environment.
//!
//! `cargo test --features driver --test repos`.

#[allow(dead_code)]
#[path = "../../core/tests/common/mod.rs"]
mod common;
#[allow(dead_code)]
mod driver;
#[allow(dead_code)]
#[path = "../../core/tests/common/repos.rs"]
mod repos;

use common::{TempDir, snapshot};
use driver::{APP, App, KEY, PROJECT_MENU, set_home};
use std::collections::BTreeSet;
use std::process::Command;

/// The name of the row of a change, from how the test repositories write it.
fn row(change: &str) -> String {
    let [group, kind, path] = change.splitn(3, ' ').collect::<Vec<_>>()[..] else {
        panic!("{change}");
    };
    let group = match group {
        "conflict" => "In conflict",
        "unstaged" => "Unstaged",
        _ => "Staged",
    };
    if let ("R", Some((from, path))) = (kind, path.split_once(" -> ")) {
        return format!("{group}: {path}, Renamed from {from}");
    }
    let kind = match kind {
        "M" => "Modified",
        "A" => "Added",
        "D" => "Deleted",
        "T" => "Type changed",
        "U" => "Untracked",
        "C" => "In conflict",
        _ => "Could not compare",
    };
    // The app shows that it is a folder in another way.
    format!("{group}: {}, {kind}", path.trim_end_matches('/'))
}

/// Puts first in the path a `git` that only leaves a trace. Windows starts only an `.exe` by its name, so
/// there this proves nothing, and the check of the source code is the one that counts.
#[cfg(unix)]
fn trap_git(command: &mut Command, base: &std::path::Path, traces: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let bin = base.join("bin");
    let git = bin.join("git");
    std::fs::create_dir(&bin).unwrap();
    let text = format!("#!/bin/sh\necho ran >> '{}/git'\n", traces.display());
    std::fs::write(&git, text).unwrap();
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var("PATH").unwrap();
    let path = format!("{}:{path}", bin.display());
    let mut status = Command::new("sh");
    status.args(["-c", "git status"]).env("PATH", &path);
    assert!(status.status().unwrap().success());
    assert_eq!(repos::ran(traces), ["git"]);
    std::fs::remove_file(traces.join("git")).unwrap();
    command.env("PATH", path);
}

#[test]
fn reading_each_repository_changes_nothing_and_runs_nothing() {
    let dir = TempDir::new("app-repos");
    let home = TempDir::new("app-repos-home");
    let mut all = repos::build(&dir.0);
    repos::check_that_programs_run(&dir.0);
    let (programs, traces) = repos::programs(&dir.0, "programs");
    all.push(programs);

    let mut command = Command::new(APP);
    command.args(all.iter().map(|r| &r.folder));
    set_home(&mut command, &home.0);
    #[cfg(unix)]
    trap_git(&mut command, &dir.0, &traces);
    let before = snapshot(&dir.0);
    let mut app = App::start(command);
    app.tell("wait 1000");
    app.tell("resize 1000 700");
    let mut blamed = 0;
    for repo in &all {
        // The one of before was closed, so this one is the first.
        app.tell(&format!("key {KEY}-1"));
        app.until("find role:tree", |e| !e.is_null());
        for _ in 0..4 {
            app.tell("key down enter");
            app.tell("wait 50");
        }
        // Who wrote each line of the last file, if there is one. An error is an answer too.
        if app.tell("find role:button label:Blame")["count"] == 1 {
            app.tell("click role:button label:Blame");
            app.until("find role:group id:line-commit", |e| {
                (e["label"].as_str()).is_some_and(|label| !label.starts_with("Finding"))
            });
            blamed += 1;
        }
        app.tell("click role:tab label:Changes");
        let expected: BTreeSet<_> = match repo.name {
            // The accepted difference: comparing them needs the program.
            "filter" => ["unstaged ? changed.up", "unstaged ? touched.up"]
                .map(row)
                .into(),
            _ => repo.changes.iter().map(|c| row(c)).collect(),
        };
        let mut rows = BTreeSet::new();
        for _ in 0..100 {
            let found = app.tell("find role:listitem");
            let labels = found["elements"].as_array().unwrap().iter();
            rows = labels
                .map(|e| e["label"].as_str().unwrap().into())
                .collect();
            if rows == expected {
                break;
            }
            app.tell("wait 100");
        }
        assert_eq!(rows, expected, "{}", repo.name);
        // Two clicks open the changes of each one in a tab to keep. A conflict opens the file.
        let mut opened = 0;
        for row in &rows {
            app.double_click(&format!("role:listitem label:'{row}'"));
            opened += usize::from(!row.starts_with("In conflict"));
            let mut tabs = 0;
            for _ in 0..100 {
                let found = app.tell("find role:tab");
                let labels = found["elements"].as_array().unwrap().iter();
                let names = labels.filter_map(|e| e["label"].as_str());
                tabs = names
                    .filter(|n| n.contains("(changes") || n.contains("(staged"))
                    .count();
                if tabs == opened {
                    break;
                }
                app.tell("wait 100");
            }
            assert_eq!(tabs, opened, "{}: {row}", repo.name);
            if row.contains("textconv.txt") || row.contains("command.txt") {
                app.until("find role:group", |e| {
                    e["label"] == "1 line added, 1 removed"
                });
            }
            // The content comes after the tab.
            app.tell("wait 100");
        }
        // The last commit, with one of its files. Both lists show at the same time.
        app.tell("click role:tab label:History");
        let nothing = match repo.name {
            "no-commits" => Some("No commits yet."),
            // Git does not know what is in it.
            "deep subfolder" => {
                Some("No commit changed this folder, which is part of a larger repository.")
            }
            _ => None,
        };
        if let Some(nothing) = nothing {
            let notice = format!("find role:group label:'{nothing}'");
            app.until(&notice, |e| !e.is_null());
        } else {
            app.until("find role:listitem", |e| !e.is_null());
            app.tell("click role:listitem nth=0");
            let has = |app: &mut App, target: &str, check: &dyn Fn(&str) -> bool| {
                for _ in 0..100 {
                    let found = app.tell(&format!("find role:{target}"));
                    let labels = found["elements"].as_array().unwrap().iter();
                    if labels.filter_map(|e| e["label"].as_str()).any(check) {
                        return;
                    }
                    app.tell("wait 100");
                }
                panic!("{}: no {target} of the last commit", repo.name);
            };
            // A commit ends with its time zone.
            has(&mut app, "listitem", &|l| l.ends_with(char::is_alphabetic));
            app.tell("key tab tab tab down enter");
            has(&mut app, "tab", &|l| {
                let hash = l.strip_suffix(')').and_then(|l| l.rsplit('(').next());
                hash.is_some_and(|h| h.len() == 7 && h.chars().all(|c| c.is_ascii_hexdigit()))
            });
            app.tell("wait 100");
        }
        app.close_project();
    }
    assert!(blamed > all.len() / 2, "only {blamed} files showed it");
    app.until(&format!("find {PROJECT_MENU}"), |e| e.is_null());
    app.tell("quit");
    assert!(app.child.wait().unwrap().success());
    assert_eq!(repos::ran(&traces), Vec::<String>::new());
    assert!(before == snapshot(&dir.0), "reading changed something");
}
