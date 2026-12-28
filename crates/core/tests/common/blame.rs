//! Who wrote each line of a file, for the core and for the real Git.

use crate::common::git;
use readtree_core::{Core, Error, ProjectId, RelPath};
use std::path::Path;
use std::sync::Arc;

/// A line that is in no commit.
pub const NOBODY: &str = "-";

/// For each line, the commit and the name that the file had there.
pub fn ours(core: &Core, id: ProjectId, file: &RelPath) -> Result<Option<Vec<String>>, Error> {
    let wanted = Arc::new(());
    let Some(blame) = core.blame(id, file, false, None, &Arc::downgrade(&wanted))? else {
        return Ok(None);
    };
    let again = core.blame(
        id,
        file,
        false,
        Some(blame.clone()),
        &Arc::downgrade(&wanted),
    );
    assert!(Arc::ptr_eq(&again?.unwrap(), &blame), "it was read again");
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
    Ok(Some(lines))
}

pub fn theirs(folder: &Path, file: &str) -> Vec<String> {
    let prefix = String::from_utf8(git(folder, &["rev-parse", "--show-prefix"])).unwrap();
    let args = [
        "--no-optional-locks",
        "blame",
        "--line-porcelain",
        "--",
        file,
    ];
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
