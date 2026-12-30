//! Who wrote each line of a file, in a long history, compared with the real Git (docs/spec.md, L1).

#[path = "common/blame.rs"]
mod blame;
#[allow(dead_code)]
mod common;

use common::{TempDir, git, snapshot};
use readtree_core::{Core, RelPath};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

/// Always the same numbers, so that a failure happens again.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: usize) -> usize {
        self.0 =
            (self.0.wrapping_mul(6_364_136_223_846_793_005)).wrapping_add(1_442_695_040_888_963);
        ((self.0 >> 33) % end as u64) as usize
    }
}

fn commit(dir: &Path, date: usize, args: &[&str]) {
    let mut git = Command::new("git");
    git.args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env(
            "GIT_COMMITTER_DATE",
            format!("{} +0000", 1_700_000_000 + date),
        )
        .current_dir(dir);
    let out = git.output().unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

/// Changes some lines in a file. Many lines are the same, as the `}` of code.
fn change(file: &Path, numbers: &mut Numbers, step: usize) {
    let text = fs::read_to_string(file).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for _ in 0..=numbers.below(3) {
        let at = numbers.below(lines.len() + 1);
        for n in 0..numbers.below(5) {
            let new = match numbers.below(3) {
                0 => "    }".into(),
                1 => String::new(),
                _ => format!("{}line {step}.{n}", " ".repeat(4 * numbers.below(3))),
            };
            lines.insert(at, new);
        }
        let at = numbers.below(lines.len() + 1);
        let end = (at + numbers.below(3)).min(lines.len());
        lines.drain(at..end);
        // As a program that formats the code does.
        let at = numbers.below(lines.len() + 1);
        let end = (at + numbers.below(25)).min(lines.len());
        let old = lines.splice(at..end, []).collect::<Vec<_>>();
        let new = match numbers.below(5) {
            0 => old.iter().map(|line| format!("\t{line} ")).collect(),
            1 => old.iter().map(|line| line.to_uppercase()).collect(),
            2 => old.chunks(2).map(|two| two.join(" ")).collect(),
            3 => (old.iter().flat_map(|line| line.split_inclusive(' ')))
                .map(String::from)
                .collect(),
            _ => (old.iter().map(|line| line.replace("line", "língua é"))).collect::<Vec<_>>(),
        };
        lines.splice(at..at, new);
    }
    fs::write(file, lines.join("\n") + "\n").unwrap();
}

#[test]
fn a_long_history_is_the_one_of_git() {
    let base = TempDir::new("blame");
    let dir = base.0.join("repo");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "core.autocrlf", "false"]);
    let mut numbers = Numbers(7);
    let mut names = ["src/a.txt", "src/b.txt", "c.txt"].map(String::from);
    fs::create_dir(dir.join("src")).unwrap();
    for name in &names {
        let text: String = (0..40).map(|n| format!("{name} {n}\n")).collect();
        fs::write(dir.join(name), text).unwrap();
    }
    git(&dir, &["add", "-A"]);
    commit(&dir, 0, &["commit", "-q", "-m", "First"]);
    let mut date = 1000;
    for step in 1..=40 {
        // Some commits have a date before the one of their parent.
        date = date + 100 - numbers.below(3) * 80;
        let side = format!("side{step}");
        let is_merge = step % 4 == 0;
        if is_merge {
            git(&dir, &["switch", "-q", "-c", &side]);
            for part in 0..2 {
                change(
                    &dir.join(&names[numbers.below(3)]),
                    &mut numbers,
                    step * 100 + part,
                );
                git(&dir, &["add", "-A"]);
                let message = ["commit", "-q", "--allow-empty", "-m", "Side"];
                commit(&dir, date + part, &message);
            }
            git(&dir, &["switch", "-q", "main"]);
        }
        let which = numbers.below(3);
        change(&dir.join(&names[which]), &mut numbers, step);
        if step % 7 == 0 {
            let name = format!("src/moved {step}.txt");
            git(&dir, &["mv", &names[which], &name]);
            names[which] = name;
        }
        git(&dir, &["add", "-A"]);
        commit(
            &dir,
            date + 5,
            &["commit", "-q", "--allow-empty", "-m", "Main"],
        );
        if is_merge {
            let way = ["ours", "theirs"][numbers.below(2)];
            let merge = ["merge", "-q", "--no-ff", "-X", way, "-m", "Merge", &side];
            commit(&dir, date + 10, &merge);
        }
    }
    // Neither of these is in a commit, and the second one has another name.
    change(&dir.join(&names[0]), &mut numbers, 1000);
    git(&dir, &["mv", &names[1], "src/last.txt"]);
    names[1] = "src/last.txt".into();
    change(&dir.join(&names[1]), &mut numbers, 1001);

    // Git takes most of the time, so each file has a thread.
    let check_file = |name: &String, least| {
        let mut all = vec![];
        for folder in [dir.clone(), dir.join("src")] {
            let core = Core::default();
            let id = core.open_picked(&folder).unwrap();
            let name = match folder == dir {
                true => name,
                false => match name.strip_prefix("src/") {
                    Some(name) => name,
                    None => continue,
                },
            };
            let file = RelPath::root().follow(&name.replace(' ', "%20")).unwrap().0;
            let ours = blame::ours(&core, id, &file).unwrap().unwrap();
            assert_eq!(ours, blame::theirs(&folder, name), "{name}");
            let mut commits = ours.clone();
            commits.sort();
            commits.dedup();
            assert!(commits.len() > least, "only {commits:?}");
            assert!(blame::check_before(&core, id, &folder, &file) > least);
            all.push(ours);
        }
        all
    };
    let check = |least| {
        let before = snapshot(&dir);
        let all: Vec<_> = std::thread::scope(|scope| {
            let check_file = &check_file;
            let files = names.each_ref();
            let files = files.map(|name| scope.spawn(move || check_file(name, least)));
            files.map(|file| file.join().unwrap()).into()
        });
        assert_eq!(before, snapshot(&dir));
        all
    };
    let all = check(5);
    // The same with half of the commits as if they were not there. Some of them are merges, and some follow another.
    let log = String::from_utf8(git(&dir, &["log", "--format=%H"])).unwrap();
    let ignored = log.lines().filter(|_| numbers.below(2) == 0);
    fs::write(dir.join("ignored"), ignored.collect::<Vec<_>>().join("\n")).unwrap();
    git(&dir, &["config", "blame.ignoreRevsFile", "ignored"]);
    assert_ne!(check(3), all);

    // Nobody waits for it anymore.
    let core = Core::default();
    let id = core.open_picked(&dir).unwrap();
    let file = RelPath::root().follow("src/last.txt").unwrap().0;
    let wanted = Arc::downgrade(&Arc::new(()));
    assert!(core.blame(id, &file, None, false, None, &wanted).is_err());
}

#[test]
fn a_line_has_a_place_before_its_commit() {
    let base = TempDir::new("before");
    let dir = &base.0;
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    let file = |name: &str| RelPath::root().follow(name).unwrap().0;
    let write = |name: &str, text: &str, date| {
        // Long lines, so that most of the renamed file is still the same.
        let text: String = (text.lines())
            .map(|line| format!("{}\n", line.repeat(if line.len() == 1 { 40 } else { 1 })))
            .collect();
        fs::write(dir.join(name), text).unwrap();
        git(dir, &["add", "-A"]);
        commit(dir, date, &["commit", "-q", "-m", "One"]);
    };
    write("old.txt", "a\nb\nc\nd\ne\nf\ng\nh\n", 0);
    git(dir, &["mv", "old.txt", "new.txt"]);
    // Two lines take the place of one, one of two, and others are only new, also after the last one.
    write("new.txt", "a\nB1\nB2\nc\nDE\nf\nnew\ng\nh\nend\nend\n", 10);
    let core = Core::default();
    let id = core.open_picked(dir).unwrap();
    let blame = blame::read(&core, id, &file("new.txt"), None);
    let blame = blame.unwrap().unwrap();
    let places = (0..11).map(|line| {
        let (_, name, line) = blame.before(line)?;
        assert_eq!(*name, file("old.txt"));
        Some(line)
    });
    let new = |line| Some(line);
    assert_eq!(
        Vec::from_iter(places),
        [
            None,
            new(1),
            new(1),
            None,
            new(3),
            None,
            new(6),
            None,
            None,
            new(7),
            new(7)
        ]
    );
    assert_eq!(blame.before(11), None);
}

#[test]
fn the_commits_to_ignore_come_from_the_files_of_git() {
    let base = TempDir::new("ignored");
    let dir = &base.0.join("repo");
    fs::create_dir_all(dir.join("sub")).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    let mut ids = vec![];
    for (date, text) in ["one two\nthree four\n", "\tone two\n\tthree four\n"]
        .into_iter()
        .enumerate()
    {
        fs::write(dir.join("sub/a.txt"), text).unwrap();
        git(dir, &["add", "-A"]);
        commit(dir, date, &["commit", "-q", "-m", "One"]);
        let id = String::from_utf8(git(dir, &["rev-parse", "HEAD"])).unwrap();
        ids.push(id.trim().to_string());
    }
    let id = &ids[1];
    git(dir, &["tag", "-a", "-m", "Tag", "v1"]);
    let tag = String::from_utf8(git(dir, &["rev-parse", "v1"])).unwrap();
    // Neither of the last two is a commit that is here.
    let tree = String::from_utf8(git(dir, &["rev-parse", "HEAD^{tree}"])).unwrap();
    let missing = format!("{}\n{tree}", "1".repeat(40));
    let outside = base.0.join("outside");
    for (file, text) in [
        (dir.join("good"), format!("# Format\r\n\n  {id} # It\r\n")),
        (dir.join("tag"), tag),
        (dir.join("other"), format!("{missing}\n")),
        (dir.join("short"), format!("{}\n", &id[..10])),
        (dir.join("name"), format!("{id}\nHEAD\n")),
        (dir.join("long"), format!("{id}\n{}", "#\n".repeat(600_000))),
        (outside.clone(), format!("{id}\n")),
    ] {
        fs::write(file, text).unwrap();
    }
    common::link("../outside", &dir.join("link"), false);
    let outside = outside.to_str().unwrap().replace('\\', "/");
    let share = format!("//{}/share/x", common::OTHER_COMPUTER);
    #[cfg(unix)]
    let pipe = {
        let pipe = Command::new("mkfifo").arg(dir.join("pipe")).status();
        assert!(pipe.unwrap().success());
        "pipe"
    };
    #[cfg(windows)]
    let pipe = "sub";

    let core = Core::default();
    // The files of a subfolder have the rules of the repository.
    let folder = dir.join("sub");
    let project = core.open_picked(&folder).unwrap();
    let file = RelPath::root().follow("a.txt").unwrap().0;
    let default = dir.join(".git-blame-ignore-revs");
    let see = |values: &[&str]| {
        let _ = Command::new("git")
            .args(["config", "--unset-all", "blame.ignoreRevsFile"])
            .current_dir(dir)
            .status();
        for value in values {
            git(dir, &["config", "--add", "blame.ignoreRevsFile", value]);
        }
        let blame = blame::read(&core, project, &file, None).unwrap().unwrap();
        let commit = blame.commit_of(&blame.runs[0]).unwrap().commit.id;
        (
            ids[0].starts_with(&commit.to_string()),
            blame.misses_ignored(),
        )
    };

    // Git does the same with these.
    for (values, skips) in [
        (&[][..], false),
        (&["good"], true),
        (&["other", "good"], true),
        (&["good", "other"], true),
        (&["", "good"], true),
        (&["tag"], true),
        (&["other"], false),
    ] {
        assert_eq!(see(values), (skips, false), "{values:?}");
        let ours = blame::ours(&core, project, &file).unwrap().unwrap();
        assert_eq!(ours, blame::theirs(&folder, "a.txt"), "{values:?}");
    }
    // Old versions of Git, such as 2.56, sort the values, so an empty one forgets nothing there.
    assert_eq!(see(&["good", ""]), (false, false));
    assert_eq!(see(&["short", "", "good"]), (true, false));
    // Old versions of Git do not know this one.
    assert_eq!(see(&[":(optional)nothing"]), (false, false));
    assert_eq!(see(&[":(optional)good"]), (true, false));
    // Git stops at some of these, waits forever at the pipe, and reads the ones outside.
    for value in [
        "nothing", "short", "name", "long", "sub", "link", pipe, &outside, &share,
    ] {
        assert_eq!(see(&[value]), (false, true), "{value}");
        assert_eq!(see(&[value, "good"]), (true, true), "{value}");
    }

    // Git reads this one without configuration since version 2.98.
    fs::copy(dir.join("good"), &default).unwrap();
    assert_eq!(see(&[]), (true, false));
    assert_eq!(see(&["other"]), (true, false));
    assert_eq!(see(&[""]), (false, false));
    fs::copy(dir.join("short"), &default).unwrap();
    assert_eq!(see(&[]), (false, true));
    fs::remove_file(&default).unwrap();
    common::link("good", &default, false);
    assert_eq!(see(&[]), (false, false));
}

/// In the long history no line depends on it.
#[test]
fn the_letter_after_an_accent_counts() {
    let base = TempDir::new("accents");
    let dir = &base.0;
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "core.autocrlf", "false"]);
    let texts = [
        "ãa ãb ãc ãd\n",
        "ãa ãb ãc ãd\nãp ãq ãr ãs zzyyx\n",
        "ãa ãb ãc ãd zzyyx\n",
    ];
    for (date, text) in texts.into_iter().enumerate() {
        fs::write(dir.join("a.txt"), text).unwrap();
        git(dir, &["add", "a.txt"]);
        commit(dir, date, &["commit", "-q", "-m", "One"]);
    }
    fs::write(dir.join("ignored"), git(dir, &["rev-parse", "HEAD"])).unwrap();
    git(dir, &["config", "blame.ignoreRevsFile", "ignored"]);
    let core = Core::default();
    let id = core.open_picked(dir).unwrap();
    let file = RelPath::root().follow("a.txt").unwrap().0;
    let ours = blame::ours(&core, id, &file).unwrap().unwrap();
    assert_eq!(ours, blame::theirs(dir, "a.txt"));
    let first = git(dir, &["rev-parse", "HEAD~2"]);
    assert!(String::from_utf8_lossy(&first).starts_with(&ours[0][..7]));
}
