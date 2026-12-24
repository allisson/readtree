//! Finds a file by its name (docs/spec.md, section 4.2, C5).

use crate::Error;
use crate::git::Rules;
use crate::path::RelPath;
use crate::read;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// The files of a project, without what Git ignores and without symbolic links.
pub struct Files(Vec<File>);

struct File {
    path: RelPath,
    /// In lower case, with `/` on every system.
    text: String,
    /// Where the file name starts in `text`.
    name: usize,
}

impl Files {
    /// The files whose path contains every word, up to `limit`. The case does not matter.
    ///
    /// First the names that start with the last word, then the ones that contain it, then the ones where
    /// only the folders do. A shorter path comes first.
    pub fn find(&self, words: &str, limit: usize) -> Vec<&RelPath> {
        let mut words = words.to_lowercase();
        if cfg!(windows) {
            words = words.replace('\\', "/");
        }
        let words: Vec<&str> = words.split_whitespace().collect();
        let last = words.last().map_or("", |w| w.rsplit('/').next().unwrap());
        let has_all = |f: &&File| words.iter().all(|w| f.text.contains(w));
        let mut found: Vec<_> = (self.0.iter().filter(has_all))
            .map(|f| {
                let name = &f.text[f.name..];
                let place = (!name.starts_with(last), !name.contains(last));
                (place, f.text.len(), &f.text, &f.path)
            })
            .collect();
        found.sort_unstable_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
        found.truncate(limit);
        found.into_iter().map(|(.., path)| path).collect()
    }
}

/// Reads every folder of the project, except the ones that Git ignores. A folder that cannot be read is
/// left out: the tree shows its error.
///
/// shortcut: it goes to the end even if the project closes meanwhile. Stop it when projects can close, in
/// phase 2.
pub(crate) fn files(root: &Path) -> Result<Files, Error> {
    let file = |path: RelPath| {
        let text = path.to_string().to_lowercase();
        let name = text.rfind('/').map_or(0, |at| at + 1);
        File { path, text, name }
    };
    Ok(Files(Walk::new(root)?.map(file).collect()))
}

/// Gives the files one by one in the order of the tree, reading each folder only when it gets there.
pub(crate) struct Walk {
    root: PathBuf,
    /// The next one is the last.
    todo: Vec<Step>,
    /// Folders that could not be read.
    pub unread: usize,
}

enum Step {
    Folder(RelPath, Option<Rc<Rules>>),
    File(RelPath),
}

impl Walk {
    pub fn new(root: &Path) -> Result<Self, Error> {
        let mut walk = Self {
            root: root.to_path_buf(),
            todo: vec![],
            unread: 0,
        };
        walk.enter(&RelPath::root(), None)?;
        Ok(walk)
    }

    fn enter(&mut self, folder: &RelPath, above: Option<Rc<Rules>>) -> Result<(), Error> {
        let dir = folder.under(&self.root);
        let mut starts_repo = *folder == RelPath::root();
        let mut entries = vec![];
        for item in fs::read_dir(&dir)?.flatten() {
            let name = item.file_name();
            if name == ".git" {
                starts_repo = true;
                continue;
            }
            // This does not follow links, so there are no cycles and nothing outside the project.
            if let Ok(kind) = item.file_type()
                && (kind.is_dir() || kind.is_file())
            {
                entries.push((name, kind.is_dir()));
            }
        }
        // Without the rules, nothing is left out, like in the tree.
        let rules = match above {
            _ if starts_repo => Rules::of(&dir),
            Some(above) => above.enter(&dir).map(Some),
            None => Ok(None),
        };
        let rules = rules.unwrap_or(None);
        let names = entries.iter().map(|(name, is_dir)| (&**name, *is_dir));
        let ignored = rules.as_ref().and_then(|r| r.ignored(&dir, names).ok());
        let mut kept: Vec<_> = (entries.into_iter().enumerate())
            .filter(|(ix, _)| !ignored.as_ref().is_some_and(|i| i[*ix]))
            .map(|(_, entry)| entry)
            .collect();
        kept.sort_by_cached_key(|(name, is_dir)| read::order(*is_dir, &name.to_string_lossy()));
        self.todo
            .extend(kept.into_iter().rev().map(|(name, is_dir)| {
                let path = folder.child(&name);
                match is_dir {
                    true => Step::Folder(path, rules.clone()),
                    false => Step::File(path),
                }
            }));
        Ok(())
    }
}

impl Iterator for Walk {
    type Item = RelPath;

    fn next(&mut self) -> Option<RelPath> {
        loop {
            match self.todo.pop()? {
                Step::File(path) => return Some(path),
                Step::Folder(path, rules) => {
                    self.unread += usize::from(self.enter(&path, rules).is_err());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_names_come_first() {
        let file = |path: &str| {
            let text = path.to_lowercase();
            let name = text.rfind('/').map_or(0, |at| at + 1);
            let path = RelPath::parse(path).unwrap();
            File { path, text, name }
        };
        let files = Files(
            [
                "station/index.py",
                "tests/test_forecast.py",
                "src/tide/forecast.py",
                "src/tide/Stations.py",
                "docs/Área.md",
                "README.md",
            ]
            .map(file)
            .into(),
        );
        let find = |words: &str, limit| {
            let found = files.find(words, limit);
            found.iter().map(|p| p.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(
            find("ST", 9),
            [
                "src/tide/Stations.py",
                "src/tide/forecast.py",
                "tests/test_forecast.py",
                "station/index.py",
            ]
        );
        assert_eq!(find("st", 1), ["src/tide/Stations.py"]);
        assert_eq!(find("src fore", 9), ["src/tide/forecast.py"]);
        assert_eq!(find("tide/st", 9), ["src/tide/Stations.py"]);
        assert_eq!(find("área", 9), ["docs/Área.md"]);
        assert_eq!(find("nothing", 9), [""; 0]);
        assert_eq!(find(" ", 9).len(), 6);
    }
}
