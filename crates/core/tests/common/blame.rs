//! Who wrote each line of a file, for the core and for the real Git.

use crate::common::git;
use readtree_core::{Blame, CommitId, Core, Error, ProjectId, RelPath};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

/// A line that is in no commit.
pub const NOBODY: &str = "-";

/// For each line, the commit and the name that the file had there.
pub fn ours(core: &Core, id: ProjectId, file: &RelPath) -> Result<Option<Vec<String>>, Error> {
    Ok(read(core, id, file, None)?.map(|blame| lines(&blame)))
}

pub fn read(
    core: &Core,
    id: ProjectId,
    file: &RelPath,
    at: Option<CommitId>,
) -> Result<Option<Arc<Blame>>, Error> {
    let wanted = Arc::new(());
    let Some(blame) = core.blame(id, file, at, false, None, &Arc::downgrade(&wanted))? else {
        return Ok(None);
    };
    let again = core.blame(
        id,
        file,
        at,
        false,
        Some(blame.clone()),
        &Arc::downgrade(&wanted),
    );
    assert!(Arc::ptr_eq(&again?.unwrap(), &blame), "it was read again");
    Ok(Some(blame))
}

fn lines(blame: &Blame) -> Vec<String> {
    let mut lines = vec![];
    for run in &blame.runs {
        assert_eq!(run.lines.start, lines.len(), "a line is missing");
        assert!(!run.lines.is_empty());
        let line = match blame.commit_of(run) {
            Some(of) => {
                let file = of.file.as_ref().map(|(path, _)| path.to_string());
                format!("{} {}", of.commit.id, file.unwrap_or_default())
            }
            None => NOBODY.into(),
        };
        lines.extend(run.lines.clone().map(|_| line.clone()));
    }
    assert_eq!(lines.len(), blame.lines());
    lines
}

/// Compares the blame from before each commit of the file with the real Git. Returns how many had one.
pub fn check_before(core: &Core, id: ProjectId, folder: &Path, file: &RelPath) -> usize {
    let blame = read(core, id, file, None).unwrap().unwrap();
    let mut count = 0;
    for run in &blame.runs {
        let Some(of) = blame.commit_of(run) else {
            assert_eq!(blame.before(run.lines.start), None, "{file}");
            continue;
        };
        let name = format!("{file}, before {}", of.commit.id);
        let parent = format!("{}^", of.commit.id);
        let Some((commit, old, _)) = blame.before(run.lines.start) else {
            // There is no parent, or it does not have the file. The name may be of a folder there.
            let Some((path, _)) = &of.file else { continue };
            let mut git = Command::new("git");
            git.args(["cat-file", "blob", &format!("{parent}:./{path}")]);
            let out = git.current_dir(folder).output().unwrap();
            assert!(!out.status.success(), "{name}");
            continue;
        };
        let theirs = git(folder, &["rev-parse", "--short=7", &parent]);
        assert_eq!(commit.to_string(), String::from_utf8_lossy(&theirs).trim());
        let before = read(core, id, old, Some(commit)).unwrap().unwrap();
        let theirs = theirs_at(folder, Some(&parent), &old.to_string());
        assert_eq!(lines(&before), theirs, "{name}");
        for line in run.lines.clone() {
            let (.., line) = blame.before(line).unwrap();
            assert!(line < before.lines().max(1), "{name}: {line}");
        }
        count += 1;
    }
    count
}

pub fn theirs(folder: &Path, file: &str) -> Vec<String> {
    theirs_at(folder, None, file)
}

fn theirs_at(folder: &Path, commit: Option<&str>, file: &str) -> Vec<String> {
    let prefix = String::from_utf8(git(folder, &["rev-parse", "--show-prefix"])).unwrap();
    let mut args = vec!["--no-optional-locks", "blame", "--line-porcelain"];
    args.extend(commit);
    args.extend(["--", file]);
    let out = git(folder, &args);
    // The content may not be text.
    let out = String::from_utf8_lossy(&out);
    let (mut lines, mut id) = (vec![], None);
    for line in out.split('\n') {
        if line.starts_with('\t') {
            id = None;
        } else if id.is_none() {
            id = line.get(..7);
        } else if let Some(name) = line.strip_prefix("filename ") {
            let id = id.unwrap();
            // Git puts a name with other characters between quotes.
            let name = name.strip_prefix(prefix.trim_end()).unwrap_or_default();
            lines.push(match id == "0000000" {
                true => NOBODY.into(),
                false => format!("{id} {name}"),
            });
        }
    }
    lines
}
