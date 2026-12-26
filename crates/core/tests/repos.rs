//! Checks with the real Git that each test repository has the case it was made for, and that the core lists
//! the same changes, with the same lines (docs/spec.md, G3, G4 and G5).
//! One test in its own process, because it changes the environment.

#[allow(dead_code)]
mod common;
#[path = "common/repos.rs"]
mod repos;

use common::{TempDir, git, snapshot};
use readtree_core::{Change, ChangeKind, Core, Error, Group, Head, NotText, ProjectId, RelPath};
use std::collections::BTreeSet;
use std::fs;
use std::ops::Range;
use std::path::Path;

/// The list of the core, written like the one of Git.
fn listed(core: &Core, id: ProjectId) -> Result<BTreeSet<String>, Error> {
    let changes = core.status(id)?.unwrap().changes;
    let line = |c: &readtree_core::Change| {
        let group = match c.group {
            Group::Conflict => "conflict",
            Group::Unstaged => "unstaged",
            Group::Staged => "staged",
        };
        let kind = match c.kind {
            ChangeKind::Modified => "M",
            ChangeKind::Added => "A",
            ChangeKind::Deleted => "D",
            ChangeKind::Type => "T",
            ChangeKind::Untracked => "U",
            ChangeKind::Conflict => "C",
            ChangeKind::NotCompared => "?",
        };
        let end = if c.is_folder { "/" } else { "" };
        format!("{group} {kind} {}{end}", c.path)
    };
    let lines: BTreeSet<_> = changes.iter().map(line).collect();
    assert_eq!(lines.len(), changes.len(), "something is there twice");
    Ok(lines)
}

/// The two modes and the lines of a diff of one file, in the format of Git.
fn lines(patch: &str, modes: [Option<u32>; 2]) -> (Vec<String>, [Option<u32>; 2]) {
    let mut lines: Vec<_> = (patch.split_inclusive('\n'))
        .skip_while(|l| !l.starts_with("@@"))
        .filter(|l| l.starts_with(['+', '-', '\\']))
        .map(String::from)
        .collect();
    // Git shows a change of type as two files.
    lines.retain(|l| !l.starts_with("--- ") && !l.starts_with("+++ "));
    (lines, modes)
}

/// What Git says of the same change.
fn reference(folder: &Path, change: &Change) -> (Vec<String>, [Option<u32>; 2]) {
    let path = change.path.to_string();
    let mut args = vec!["--no-optional-locks", "diff", "--no-ext-diff"];
    args.push("--ignore-submodules=dirty");
    if change.group == Group::Staged {
        args.push("--cached");
    }
    args.extend(["--", &path]);
    let patch = String::from_utf8(git(folder, &args)).unwrap();
    args.insert(3, "--raw");
    let raw = String::from_utf8(git(folder, &args)).unwrap();
    let mode = |text: &str| u32::from_str_radix(text, 8).ok().filter(|m| *m > 0);
    lines(&patch, [mode(&raw[1..7]), mode(&raw[8..14])])
}

/// The lines of the new version that Git says that changed.
fn changed_lines(folder: &Path, change: &Change, mode: Option<u32>) -> Vec<Range<usize>> {
    if !matches!(mode, Some(0o100644 | 0o100755)) {
        return vec![];
    }
    let path = change.path.to_string();
    let args = ["--no-optional-locks", "diff", "--no-ext-diff", "-U0", "--"];
    let patch = String::from_utf8(git(folder, &[&args[..], &[&path]].concat())).unwrap();
    let hunks = patch.lines().filter(|l| l.starts_with("@@ "));
    let ranges = hunks.map(|hunk| {
        let new = hunk.split(' ').nth(2).unwrap().trim_start_matches('+');
        let (start, count) = new.split_once(',').unwrap_or((new, "1"));
        let [start, count] = [start, count].map(|n| n.parse::<usize>().unwrap());
        // Without lines, it is the one before.
        let start = start - count.min(1);
        start..start + count
    });
    let ranges: Vec<_> = ranges.collect();
    // Git shows a change of type as two files.
    let skip = usize::from(change.kind == ChangeKind::Type);
    ranges[skip..].into()
}

/// Compares each diff with the one of Git.
fn check_diffs(core: &Core, id: ProjectId, repo: &repos::Repo) {
    for change in core.status(id).unwrap().unwrap().changes {
        let name = format!("{}: {}", repo.name, change.path);
        let diff = core.diff(id, change.group, &change.path, false);
        let text = || fs::read_to_string(repo.folder.join(change.path.to_string())).unwrap();
        match (repo.name, change.kind) {
            (_, ChangeKind::Conflict) => {}
            (_, ChangeKind::NotCompared) => assert_eq!(diff, Err(Error::NeedsFilter), "{name}"),
            ("partial", _) => assert_eq!(diff, Err(Error::MissingObject), "{name}"),
            ("not-text", _) => {
                let (why, old, new) = match change.path.name() == "a.bin" {
                    true => (Error::Binary, 2, 3),
                    false => (Error::UnsupportedEncoding, 2, 2),
                };
                let not_text = NotText {
                    why,
                    old_size: Some(old),
                    new_size: Some(new),
                };
                let diff = diff.unwrap();
                assert_eq!(diff.not_text, Some(not_text), "{name}");
                assert!(!diff.patch.contains("@@"), "{name}");
            }
            _ if change.is_folder => assert_eq!(diff, Err(Error::NotAFile), "{name}"),
            // Git does not compare the ones that it does not know.
            (_, ChangeKind::Untracked) if change.path.name() == "folder" => {
                assert_eq!(diff.unwrap().new_mode, Some(0o120000), "{name}");
            }
            (_, ChangeKind::Untracked) => {
                let diff = diff.unwrap();
                let added = text().lines().map(|l| format!("+{l}\n")).collect();
                let modes = [diff.old_mode, diff.new_mode];
                assert_eq!(lines(&diff.patch, modes), (added, [None, Some(0o100644)]));
            }
            _ => {
                let diff = diff.unwrap_or_else(|e| panic!("{name}: {e}"));
                let ours = lines(&diff.patch, [diff.old_mode, diff.new_mode]);
                assert_eq!(ours, reference(&repo.folder, &change), "{name}");
                if change.group == Group::Unstaged {
                    let lines = core.changed_lines(id, &change.path, false);
                    let expected = changed_lines(&repo.folder, &change, diff.new_mode);
                    assert_eq!(lines, Ok(expected), "{name}");
                }
            }
        }
    }
}

#[test]
fn each_repository_has_its_case() {
    let base = TempDir::new("repos");
    let all = repos::build(&base.0);
    let before = snapshot(&base.0);
    for repo in &all {
        let expected: BTreeSet<_> = repo.changes.iter().map(|c| c.to_string()).collect();
        assert_eq!(repos::changes(&repo.folder), expected, "{}", repo.name);

        // The files can be read in all of them, and the branch in all that the core supports.
        let core = Core::default();
        let id = core.open_picked(&repo.folder).unwrap();
        assert!(!core.list(id, &RelPath::root()).unwrap().is_empty());
        let list = listed(&core, id);
        match repo.name {
            "reftable" | "sha256-reftable" => assert_eq!(list, Err(Error::UnsupportedRepository)),
            // The accepted difference: comparing them needs the program.
            "filter" => {
                let expected = ["unstaged ? changed.up", "unstaged ? touched.up"];
                assert_eq!(list, Ok(expected.map(String::from).into()));
            }
            name => assert_eq!(list, Ok(expected), "{name}"),
        }
        if !repo.name.contains("reftable") {
            check_diffs(&core, id, repo);
        }
        let head = core.head(id);
        match repo.name {
            "reftable" | "sha256-reftable" => assert!(head.is_err()),
            "no-commits" => assert_eq!(head, Ok(Some(Head::NoCommits("main".into())))),
            "worktree" => assert_eq!(head, Ok(Some(Head::Branch("other".into())))),
            name => assert_eq!(head, Ok(Some(Head::Branch("main".into()))), "{name}"),
        }
    }
    assert_eq!(before, snapshot(&base.0), "reading changed something");

    // Only an administrator can give a file to another person, so Git is told that the owner is another.
    // shortcut: the core never sees such a repository, until a system of the tests can make one.
    let mut other_owner = repos::reference(&all[0].folder);
    let out = other_owner.env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1");
    let out = out.output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(error.contains("dubious ownership"), "{error}");
}
