//! Checks with the real Git that each test repository has the case it was made for, and that the core lists
//! the same changes, with the same lines (docs/spec.md, G3, G4 and G5).
//! One test in its own process, because it changes the environment.

#[path = "common/blame.rs"]
mod blame;
#[allow(dead_code)]
mod common;
#[path = "common/repos.rs"]
mod repos;

use common::{TempDir, git, snapshot};
use readtree_core::{
    Change, ChangeKind, ChangedFile, Core, Error, FileDiff, Group, Head, Kind, NotText, ProjectId,
    Query, RelPath, Versions,
};
use std::collections::BTreeSet;
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::thread::sleep;
use std::time::Duration;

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
            ChangeKind::Renamed => "R",
            ChangeKind::Type => "T",
            ChangeKind::Untracked => "U",
            ChangeKind::Conflict => "C",
            ChangeKind::NotCompared => "?",
        };
        let end = if c.is_folder { "/" } else { "" };
        let from = c
            .from
            .as_ref()
            .map_or(String::new(), |f| format!("{f} -> "));
        format!("{group} {kind} {from}{}{end}", c.path)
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
fn reference(
    folder: &Path,
    change: &Change,
    ignore_spaces: bool,
) -> (Vec<String>, [Option<u32>; 2]) {
    let path = change.path.to_string();
    let from = change.from.as_ref().map(|from| from.to_string());
    let mut args = vec!["--no-optional-locks", "diff", "--no-ext-diff", "-M"];
    args.push("--ignore-submodules=dirty");
    if change.group == Group::Staged {
        args.push("--cached");
    }
    args.extend(["--", &path]);
    args.extend(from.as_deref());
    args.insert(3, "--raw");
    let raw = String::from_utf8(git(folder, &args)).unwrap();
    // Only for the lines, because it also leaves the file out of the list above.
    args[3] = if ignore_spaces { "-w" } else { "--patch" };
    let patch = String::from_utf8(git(folder, &args)).unwrap();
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
        let (which, from) = (Versions::Local(change.group), change.from.as_ref());
        let diff = core.diff(id, which, &change.path, from, false, false);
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
                assert_eq!(diff.from, change.from, "{name}");
                let ours = lines(&diff.patch, [diff.old_mode, diff.new_mode]);
                assert_eq!(ours, reference(&repo.folder, &change, false), "{name}");
                let loose = core.diff(id, which, &change.path, from, false, true);
                let loose = loose.unwrap();
                let modes = [loose.old_mode, loose.new_mode];
                let ours = lines(&loose.patch, modes);
                assert_eq!(ours, reference(&repo.folder, &change, true), "{name}");
                let hides_all = ours.0.is_empty() && diff.patch.contains("\n@@");
                assert_eq!(loose.only_spaces, hides_all, "{name}");
                assert!(!diff.only_spaces, "{name}");
                if change.group == Group::Unstaged {
                    let lines = core.changed_lines(id, &change.path, false);
                    let expected = changed_lines(&repo.folder, &change, diff.new_mode);
                    assert_eq!(lines, Ok(expected), "{name}");
                }
            }
        }
    }
}

/// Compares the commits, their files and the lines of each one with the real Git.
fn check_history(core: &Core, id: ProjectId, repo: &repos::Repo) -> usize {
    let text = |args: &[&str]| String::from_utf8(git(&repo.folder, args)).unwrap();
    let mut history = core.history(id, None, None).unwrap().unwrap();
    let mut commits = vec![];
    while !history.is_done() {
        commits.extend(core.commits(id, &mut history).unwrap());
    }
    let again = core.history(id, None, None).unwrap().unwrap();
    assert_eq!(again, history, "{}", repo.name);
    if repo.name == "no-commits" {
        assert_eq!(commits, []);
        return 0;
    }
    let mut log = vec!["log", "--no-show-signature", "--format=%h|%an|%ai|%s"];
    log.extend(["--abbrev=7", "HEAD"]);
    if history.is_part {
        log.extend(["--", "."]);
    }
    let ours = (commits.iter()).map(|c| format!("{}|{}|{}|{}", c.id, c.author, c.date, c.subject));
    let ours: Vec<_> = ours.collect();
    assert_eq!(ours, Vec::from_iter(text(&log).lines()), "{}", repo.name);

    // By the message, as Git does, by the name of the author, or by the hash.
    let last = text(&["rev-parse", "HEAD"]).trim().to_uppercase();
    for wanted in [
        "SIDE",
        " date ",
        "ção",
        "T",
        "t@t",
        &last[..5],
        &last[..3],
        &last,
    ] {
        let (term, grep) = (wanted.trim(), format!("--grep={}", wanted.trim()));
        let mut log = vec!["log", "--no-show-signature", "--format=%h", "--abbrev=7"];
        log.extend(["-i", "-F", &grep, "HEAD"]);
        if history.is_part {
            log.extend(["--", "."]);
        }
        let by_message = text(&log);
        let theirs = commits.iter().filter(|c| {
            let id = c.id.to_string();
            by_message.lines().any(|line| line == id)
                || c.author.to_lowercase().contains(&term.to_lowercase())
                || term.len() > 3 && last.starts_with(term) && last.starts_with(&id.to_uppercase())
        });
        let mut found = again.clone();
        found.find(wanted);
        let mut ours = vec![];
        while !found.is_done() {
            ours.extend(core.commits(id, &mut found).unwrap());
        }
        let name = format!("{}: {wanted}", repo.name);
        assert_eq!(ours, Vec::from_iter(theirs.cloned()), "{name}");
    }
    let mut found = again.clone();
    // Git compares these letters only in some languages of the system.
    found.find("ÇÃO");
    let mut count = 0;
    while !found.is_done() {
        count += core.commits(id, &mut found).unwrap().len();
    }
    let has_body = commits.iter().any(|c| c.subject == "Side in two lines");
    assert_eq!(count, usize::from(has_body), "{}", repo.name);

    for commit in &commits {
        let (id_text, name) = (commit.id.to_string(), format!("{}: {commit:?}", repo.name));
        let details = core.commit(id, commit.id).unwrap();
        assert_eq!(
            details.message,
            text(&["log", "-1", "--format=%B", &id_text]).trim()
        );
        let parents = text(&["log", "-1", "--format=%p", &id_text]);
        let first = parents.split_whitespace().next();
        assert_eq!(details.is_merge, parents.split_whitespace().count() > 1);
        // The empty folder, which every repository knows.
        let empty = text(&["hash-object", "-t", "tree", "--stdin"]);
        let diff = |options: &[&str], end: &[&str]| {
            let first = first.unwrap_or(empty.trim());
            let args = ["diff", "--no-ext-diff", "-M", "--relative"];
            text(&[&args[..], options, &[first, &id_text], end].concat())
        };
        let files = diff(&["--name-status", "-z"], &["--"]);
        assert_eq!(
            repos::names(&details.files),
            repos::names_of_git(&files),
            "{name}"
        );
        for ChangedFile { path, from, .. } in &details.files {
            let versions = Versions::Commit(commit.id);
            let ours = core.diff(id, versions, path, from.as_ref(), false, false);
            if repo.name == "partial" {
                assert_eq!(ours, Err(Error::MissingObject), "{name}");
                continue;
            }
            let ours = ours.unwrap();
            assert_eq!(ours.from, *from, "{name}");
            check_version(core, id, repo, path, &ours);
            let loose = core.diff(id, versions, path, from.as_ref(), false, true);
            if ours.not_text.is_some() {
                assert!(["not-text", "renames"].contains(&repo.name), "{name}");
                continue;
            }
            let path = path.to_string();
            // The same name was a folder before, and Git would show what was in it too.
            let inside = format!(":(exclude){path}/*");
            let from = from.as_ref().map(|from| from.to_string());
            let mut end = vec!["--", &path, &inside];
            end.extend(from.as_deref());
            let (patch, raw) = (diff(&["--no-textconv"], &end), diff(&["--raw"], &end));
            let mode = |text: &str| u32::from_str_radix(text, 8).ok().filter(|m| *m > 0);
            let theirs = lines(&patch, [mode(&raw[1..7]), mode(&raw[8..14])]);
            assert_eq!(
                lines(&ours.patch, [ours.old_mode, ours.new_mode]),
                theirs,
                "{name}: {path}"
            );
            let theirs = diff(&["--no-textconv", "-w"], &end);
            let ours = lines(&loose.unwrap().patch, [None; 2]);
            assert_eq!(ours, lines(&theirs, [None; 2]), "{name}: {path}");
        }
    }
    commits.len()
}

/// Compares the version that opens from a diff with the one of `git show`.
fn check_version(core: &Core, id: ProjectId, repo: &repos::Repo, path: &RelPath, diff: &FileDiff) {
    let name = format!("{}: {path}", repo.name);
    let is_file = |mode: u32| mode >> 12 == 0o10;
    let Some(commit) = diff.commit else {
        assert!(!is_file(diff.new_mode.or(diff.old_mode).unwrap()), "{name}");
        return;
    };
    let theirs = git(&repo.folder, &["show", &format!("{commit}:./{path}")]);
    let ours = core.read_at(id, commit, path, false);
    match String::from_utf8(theirs) {
        Ok(text) if !text.contains('\0') => assert_eq!(ours, Ok(text), "{name}"),
        Ok(_) => assert_eq!(ours, Err(Error::Binary), "{name}"),
        Err(_) => assert_eq!(ours, Err(Error::UnsupportedEncoding), "{name}"),
    }
}

/// Compares the commits of every file that the repository ever had with the real Git. Returns how many had one.
fn check_file_history(core: &Core, id: ProjectId, repo: &repos::Repo) -> usize {
    let text = |args: &[&str]| String::from_utf8(git(&repo.folder, args)).unwrap();
    let of = |file: &str| {
        let file = RelPath::parse(file).unwrap();
        let mut history = core.file_history(id, &file).unwrap().unwrap();
        assert!(history.is_of_file() && !history.is_part);
        let mut commits = vec![];
        while !history.is_done() {
            commits.extend(core.commits(id, &mut history).unwrap());
        }
        commits
    };
    assert_eq!(of("never/was here.txt"), []);
    if repo.name == "no-commits" {
        assert_eq!(of("staged.txt"), []);
        return 0;
    }
    let format = ["log", "--format=", "-m", "--name-only", "--relative", "-z"];
    let files = text(&format);
    let files: BTreeSet<_> = files.split('\0').map(str::trim).collect();
    let mut count = 0;
    for file in files.into_iter().filter(|file| !file.is_empty()) {
        let (ours, name) = (of(file), format!("{}: {file}", repo.name));
        let mut ids: Vec<_> = ours.iter().map(|c| c.id.to_string()).collect();
        let log = ["log", "--follow", "--format=%h", "--abbrev=7", "--", file];
        let theirs = text(&log);
        let mut theirs: Vec<_> = theirs.lines().collect();
        match repo.name {
            // Some versions of Git, such as 2.54 and 2.98, have only the new name by then, and leave out
            // what the other side did with the old one. Others, such as 2.56, list it as we do.
            "renamed on one side" | "renamed outside" if theirs.len() == 5 => {
                let at = ours.iter().position(|c| c.subject == "Side, after");
                assert_eq!(at, Some(2), "{name}");
                ids.remove(2);
            }
            // Git also follows a file with the same content that is still there.
            _ if file.ends_with("copy.txt") => {
                let more = theirs.drain(1..).count();
                assert!([5, 6].contains(&more), "{name}: {more}");
            }
            // In the last one, the name was of a folder.
            "shallow" if file == "a.txt" => assert_eq!(theirs.drain(1..).count(), 1),
            _ => {}
        }
        assert_eq!(ids, theirs, "{name}");
        for commit in &ours {
            let files = core.commit(id, commit.id).unwrap().files;
            let has = |path: &RelPath| {
                (files.iter()).any(|f| f.path == *path || f.from.as_ref() == Some(path))
            };
            match &commit.file {
                Some(path) => assert!(has(path), "{name}: {commit:?}"),
                None => assert_eq!(repo.name, "renamed outside", "{commit:?}"),
            }
        }
        count += usize::from(!ours.is_empty());
    }
    count
}

/// Compares who wrote each line of every file with the real Git. Returns how many files had a commit.
fn check_blame(core: &Core, id: ProjectId, repo: &repos::Repo) -> usize {
    // Without `--sparse`, Git writes objects to list the folders of a sparse index.
    let tracked = String::from_utf8(git(&repo.folder, &["ls-files", "--sparse", "-z"])).unwrap();
    let tracked: BTreeSet<_> = tracked.split_terminator('\0').collect();
    let modes =
        String::from_utf8(git(&repo.folder, &["ls-files", "--sparse", "-s", "-z"])).unwrap();
    let links = modes.split('\0').filter(|line| line.starts_with("120000 "));
    let links: BTreeSet<_> = links.map(|line| line.split_once('\t').unwrap().1).collect();
    let mut folders = vec![RelPath::root()];
    let mut count = 0;
    while let Some(folder) = folders.pop() {
        for entry in core.list(id, &folder).unwrap() {
            if entry.kind == Kind::Folder {
                folders.push(entry.path);
                continue;
            }
            let (path, name) = (
                entry.path.to_string(),
                format!("{}: {}", repo.name, entry.path),
            );
            let is_link = fs::symlink_metadata(repo.folder.join(&path))
                .unwrap()
                .is_symlink();
            // On the disk it may be a regular file, and for Git still a link.
            let is_link = is_link || links.contains(&*path);
            let ours = blame::ours(core, id, &entry.path);
            match repo.name {
                _ if is_link => assert_eq!(ours, Ok(None), "{name}"),
                "filter" if path.ends_with(".up") => {
                    assert!(
                        matches!(ours, Ok(Some(_)) | Err(Error::NeedsFilter)),
                        "{name}"
                    )
                }
                // Git would download the content that is missing.
                "partial" => match &*path {
                    "a.txt" => assert_eq!(ours, Err(Error::MissingObject)),
                    _ => assert!(ours.unwrap().is_some(), "{name}"),
                },
                // With this index, `git blame` writes objects. The only file changed after the commit.
                "sparse-index" => {
                    assert_eq!(ours, Ok(Some(vec![blame::NOBODY.into()])), "{name}")
                }
                // Git refuses both.
                _ if !tracked.contains(&*path) || repo.name == "no-commits" => {
                    let ours = ours.unwrap().unwrap();
                    assert!(
                        ours.iter().all(|line| line == blame::NOBODY),
                        "{name}: {ours:?}"
                    );
                }
                _ => {
                    let theirs = blame::theirs(&repo.folder, &path);
                    count += usize::from(theirs.iter().any(|line| line != blame::NOBODY));
                    assert_eq!(ours, Ok(Some(theirs)), "{name}");
                    if repo.name == "shallow" {
                        check_missing_parent(core, id, &entry.path);
                    } else {
                        blame::check_before(core, id, &repo.folder, &entry.path);
                    }
                }
            }
        }
    }
    count
}

/// The first commits of a shallow clone have the name of their parent, but not the parent.
fn check_missing_parent(core: &Core, id: ProjectId, file: &RelPath) {
    let blame = blame::read(core, id, file, None).unwrap().unwrap();
    for (commit, path, _) in (0..blame.lines()).filter_map(|line| blame.before(line)) {
        if let Err(e) = blame::read(core, id, path, Some(commit)) {
            assert_eq!(e, Error::MissingObject);
            let text = core.read_at(id, commit, path, false);
            assert_eq!(text, Err(Error::MissingObject));
        }
    }
}

/// Compares every two branches or tags, and says how many had a difference.
fn check_branches(core: &Core, id: ProjectId, repo: &repos::Repo) -> usize {
    let text = |args: &[&str]| String::from_utf8(git(&repo.folder, args)).unwrap();
    let mut branches = core.branches(id).unwrap();
    let format = "--format=%(refname)";
    let theirs = text(&[
        "for-each-ref",
        format,
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ]);
    let theirs = theirs.lines().filter(|name| !name.ends_with("/HEAD"));
    // The whole names, because a tag may have the name of a branch.
    let mut names: Vec<_> = theirs.map(String::from).collect();
    let short = |name: &String| name.splitn(3, '/').nth(2).unwrap().to_string();
    let theirs = names
        .iter()
        .map(|n| (short(n), n.starts_with("refs/tags/")));
    let ours = branches.iter().map(|b| (b.to_string(), b.is_tag()));
    assert_eq!(
        Vec::from_iter(ours),
        Vec::from_iter(theirs),
        "{}",
        repo.name
    );

    // This one leads to a file.
    if let Some(at) = names.iter().position(|name| name == "refs/tags/a-file") {
        let tag = branches.remove(at);
        names.remove(at);
        assert_eq!(core.history(id, Some(&tag), None), Err(Error::NotACommit));
        assert_eq!(core.history(id, None, Some(&tag)), Err(Error::NotACommit));
    }
    // Any commit takes the place of a branch, here the first one of the current branch and the last one.
    if let Ok(Some(mut history)) = core.history(id, None, None) {
        let mut commits = vec![];
        while !history.is_done() {
            commits.extend(core.commits(id, &mut history).unwrap());
        }
        for commit in [commits.first(), commits.last()].into_iter().flatten() {
            let whole = text(&["rev-parse", &commit.id.to_string()]);
            let whole = whole.trim();
            let found = core.commits_like(id, &whole.to_uppercase()).unwrap();
            assert_eq!(
                found,
                [(found[0].0.clone(), commit.clone())],
                "{}",
                repo.name
            );
            assert!(found[0].0.is_commit() && !found[0].0.is_tag());
            assert_eq!(found[0].0.to_string(), whole[..7]);
            if !names.iter().any(|name| name == whole) {
                branches.push(found[0].0.clone());
                names.push(whole.into());
            }
        }
        assert_eq!(core.commits_like(id, "abc").unwrap(), []);
        assert_eq!(core.commits_like(id, "main").unwrap(), []);
    }
    let ours = names;

    // The commits without a parent.
    let first = |name: &String| text(&["rev-list", "--max-parents=0", name]);
    let first: Vec<_> = ours.iter().map(first).collect();
    let is_related = |a: usize, b: usize| first[a].lines().any(|id| first[b].contains(id));

    let compare = |a: usize| {
        let (base, base_name) = (&branches[a], &ours[a]);
        let mut different = 0;
        for (b, (branch, branch_name)) in branches.iter().zip(&ours).enumerate() {
            let name = format!("{}: {base_name}...{branch_name}", repo.name);
            let mut history = core.history(id, Some(branch), Some(base)).unwrap();
            let history = history.as_mut().unwrap();
            let mut commits = vec![];
            while !history.is_done() {
                commits.extend(core.commits(id, history).unwrap());
            }
            let ours: Vec<_> = commits.iter().map(|c| c.id.to_string()).collect();
            let range = format!("{base_name}..{branch_name}");
            let mut log = vec!["log", "--format=%h", "--abbrev=7", &range];
            if history.is_part {
                log.extend(["--", "."]);
            }
            assert_eq!(ours, Vec::from_iter(text(&log).lines()), "{name}");
            if base_name == "refs/heads/main" {
                let mut found = core.history(id, Some(branch), Some(base)).unwrap().unwrap();
                found.find("e");
                let mut ours = vec![];
                while !found.is_done() {
                    ours.extend(core.commits(id, &mut found).unwrap());
                }
                let ours: Vec<_> = ours.iter().map(|c| c.id.to_string()).collect();
                log.splice(1..1, ["-i", "-F", "--grep=e"]);
                assert_eq!(ours, Vec::from_iter(text(&log).lines()), "{name}");
            }

            let nothing = match history.is_part {
                true => text(&["rev-list", "--count", &range]).trim() == "0",
                false => commits.is_empty(),
            };
            assert_eq!(history.fork.is_none(), nothing, "{name}");
            let Some(fork) = history.fork else {
                continue;
            };
            different += 1;
            // Git refuses to compare two without a commit in common.
            assert_eq!(fork.is_related, is_related(a, b), "{name}");
            let dots = if fork.is_related { "..." } else { ".." };
            let range = format!("{base_name}{dots}{branch_name}");
            let args = ["diff", "--no-ext-diff", "-M", "--relative"];
            let theirs = text(&[&args[..], &["--name-status", "-z", &range]].concat());
            let files = core.changed_files(id, fork.from, fork.to).unwrap();
            let theirs = repos::names_of_git(&theirs);
            assert_eq!(repos::names(&files), theirs, "{name}");
            // The lines come from the same place for all, so one side is enough.
            let files = files.iter().filter(|_| base_name == "refs/heads/main");
            for ChangedFile { path, from, .. } in files {
                let versions = Versions::Between(fork.from, fork.to);
                let ours = core.diff(id, versions, path, from.as_ref(), false, false);
                let ours = ours.unwrap();
                check_version(core, id, repo, path, &ours);
                let path = path.to_string();
                let inside = format!(":(exclude){path}/*");
                let from = from.as_ref().map(|from| from.to_string());
                let mut end = vec![&*range, "--", &path, &inside];
                end.extend(from.as_deref());
                let patch = text(&[&args[..], &end].concat());
                let ours = lines(&ours.patch, [None; 2]);
                assert_eq!(ours, lines(&patch, [None; 2]), "{name}: {path}");
            }
        }
        different
    };
    // Git starts many times here.
    let all: Vec<_> = (0..branches.len()).collect();
    std::thread::scope(|scope| {
        let parts = all.chunks(all.len().div_ceil(4).max(1));
        let parts =
            parts.map(|part| scope.spawn(|| part.iter().map(|a| compare(*a)).sum::<usize>()));
        let parts: Vec<_> = parts.collect();
        parts.into_iter().map(|part| part.join().unwrap()).sum()
    })
}

/// What the interface does with the files, besides the changes. Returns how many it read.
fn read_everything(core: &Core, id: ProjectId) -> usize {
    let _watch = core.watch(id);
    let mut folders = vec![RelPath::root()];
    let mut read = 0;
    while let Some(folder) = folders.pop() {
        for entry in core.list(id, &folder).unwrap() {
            read += usize::from(core.read(id, &entry.path, false).is_ok());
            if entry.kind == Kind::Folder {
                folders.push(entry.path);
            }
        }
    }
    let wanted = Arc::new(());
    core.files(id, &Arc::downgrade(&wanted)).unwrap();
    let search = core.search(
        id,
        Query {
            term: "e".into(),
            ..Query::default()
        },
        "",
    );
    for _ in 0..3000 {
        if search.take().1.done {
            return read;
        }
        sleep(Duration::from_millis(10));
    }
    panic!("the search did not end");
}

/// A repository that names a program for everything opens, and none of them runs.
fn check_programs(base: &Path) {
    repos::check_that_programs_run(base);
    let (repo, traces) = repos::programs(base, "programs");
    let before = snapshot(base);
    let core = Core::default();
    let id = core.open_picked(&repo.folder).unwrap();
    let expected = repo.changes.iter().map(|c| c.to_string()).collect();
    assert_eq!(listed(&core, id), Ok(expected));
    assert_eq!(core.head(id), Ok(Some(Head::Branch("main".into()))));
    for change in core.status(id).unwrap().unwrap().changes {
        let diff = core.diff(
            id,
            Versions::Local(change.group),
            &change.path,
            None,
            false,
            false,
        );
        let lines = core.changed_lines(id, &change.path, false);
        let _ = blame::ours(&core, id, &change.path);
        let error = match change.path.name().as_str() {
            "clean.txt" | "process.txt" => Error::NeedsFilter,
            "missing.txt" => Error::MissingObject,
            name => {
                let patch = diff.unwrap().patch;
                assert!(patch.contains(&format!("-{name}\n+changed\n")), "{patch}");
                assert_eq!(lines.unwrap(), Vec::from_iter(Some(0..1)), "{name}");
                continue;
            }
        };
        assert_eq!(diff, Err(error), "{}", change.path);
    }
    assert_eq!(read_everything(&core, id), 6);
    assert_eq!(repos::ran(&traces), Vec::<String>::new());
    assert_eq!(before, snapshot(base), "reading changed something");
}

#[test]
fn each_repository_has_its_case() {
    let base = TempDir::new("repos");
    let all = repos::build(&base.0);
    let before = snapshot(&base.0);
    let (mut read, mut commits, mut different, mut blamed) = (0, 0, 0, 0);
    let mut followed = 0;
    for repo in &all {
        let expected: BTreeSet<_> = repo.changes.iter().map(|c| c.to_string()).collect();
        assert_eq!(repos::changes(&repo.folder), expected, "{}", repo.name);

        let core = Core::default();
        let id = core.open_picked(&repo.folder).unwrap();
        assert!(!core.list(id, &RelPath::root()).unwrap().is_empty());
        let list = listed(&core, id);
        match repo.name {
            // The accepted difference: comparing them needs the program.
            "filter" => {
                let expected = ["unstaged ? changed.up", "unstaged ? touched.up"];
                assert_eq!(list, Ok(expected.map(String::from).into()));
            }
            name => assert_eq!(list, Ok(expected), "{name}"),
        }
        check_diffs(&core, id, repo);
        commits += check_history(&core, id, repo);
        followed += check_file_history(&core, id, repo);
        different += check_branches(&core, id, repo);
        blamed += check_blame(&core, id, repo);
        read += read_everything(&core, id);
        let head = core.head(id);
        match repo.name {
            "no-commits" => assert_eq!(head, Ok(Some(Head::NoCommits("main".into())))),
            "worktree" => assert_eq!(head, Ok(Some(Head::Branch("other".into())))),
            name => assert_eq!(head, Ok(Some(Head::Branch("main".into()))), "{name}"),
        }
    }
    assert_eq!(before, snapshot(&base.0), "reading changed something");
    assert!(read > all.len(), "only {read} files were read");
    assert!(commits > all.len() + 10, "only {commits} commits were read");
    assert!(different > 100, "only {different} branches were different");
    assert!(followed > all.len(), "only {followed} files were followed");
    assert!(blamed > all.len(), "only {blamed} files had a commit");
    check_programs(&base.0);

    // Only an administrator can give a file to another person, so Git is told that the owner is another.
    // shortcut: the core never sees such a repository, until a system of the tests can make one.
    let mut other_owner = repos::reference(&all[0].folder);
    let out = other_owner.env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1");
    let out = out.output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(error.contains("dubious ownership"), "{error}");
}
