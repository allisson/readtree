//! The text that was not saved when the app had to close without asking, kept for the next time that it opens
//! (docs/spec.md, E5).

use crate::settings::{app_file, read_bytes, write_private};
use crate::{Allowed, Core, Error, Opened, ProjectId, RelPath, Session};
use std::path::PathBuf;

const FILE: &str = "drafts";

#[derive(Clone, Debug)]
pub struct Draft {
    /// The file, as it was when the person started to change it. Saving checks everything again.
    pub file: Allowed,
    pub text: String,
}

impl Core {
    /// The ones of a project that still wait for the person to save or discard them.
    pub fn drafts(&self, id: ProjectId) -> Vec<Draft> {
        let drafts = self.drafts.lock().unwrap();
        let of_project = drafts.iter().filter(|d| d.file.project == id);
        of_project.cloned().collect()
    }

    /// The files of all of them.
    pub fn draft_files(&self) -> Vec<(ProjectId, RelPath)> {
        let drafts = self.drafts.lock().unwrap();
        let file = |d: &Draft| (d.file.project, d.file.path().clone());
        drafts.iter().map(file).collect()
    }

    /// Changes them only in memory. [`Core::save`] writes them, or erases the file without any.
    pub fn set_drafts(&self, drafts: Vec<Draft>) {
        *self.drafts.lock().unwrap() = drafts;
    }

    /// The same, for the ones that were saved or discarded. Says if any was.
    pub fn keep_drafts(&self, keep: impl Fn(ProjectId, &RelPath) -> bool) -> bool {
        let mut drafts = self.drafts.lock().unwrap();
        let before = drafts.len();
        drafts.retain(|d| keep(d.file.project, d.file.path()));
        drafts.len() != before
    }

    /// Reads them, and opens their projects in `session`. As there, it does not look for the folders.
    pub(crate) fn load_drafts(&self, session: &mut Session) {
        let bytes = app_file(FILE).and_then(|f| read_bytes(&f, u64::MAX));
        let bytes = bytes.unwrap_or_default();
        let drafts = self.parse_drafts(&bytes);
        *self.saved_drafts.lock().unwrap() = bytes;
        for draft in &drafts {
            let id = draft.file.project;
            if session.projects.iter().all(|p| p.id != id) {
                session.projects.push(Opened::new(id));
            }
        }
        self.set_drafts(drafts);
    }

    pub(crate) fn save_drafts(&self) -> Result<(), Error> {
        let mut saved = self.saved_drafts.lock().unwrap();
        let bytes = self.draft_bytes();
        if *saved != bytes {
            write_private(FILE, &bytes)?;
            *saved = bytes;
        }
        Ok(())
    }

    /// Six parts for each one, with the size of each part in a line before it.
    ///
    /// shortcut: a path that is not valid text is left out, as in `session.rs`. Write its bytes if someone has a
    /// project like that.
    fn draft_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![];
        for Draft { file, text } in self.drafts.lock().unwrap().iter() {
            let (root, named) = self.roots(file.project);
            let paths = [&root, &named, file.path().as_path()].map(|p| p.to_str());
            let [Some(root), Some(named), Some(path)] = paths else {
                continue;
            };
            let crlf = if file.crlf { "crlf" } else { "" };
            let start = [root, named, path, crlf].map(str::as_bytes);
            for part in start.into_iter().chain([&file.known, text.as_bytes()]) {
                bytes.extend(format!("{}\n", part.len()).as_bytes());
                bytes.extend(part);
            }
        }
        bytes
    }

    /// Stops at what it does not understand.
    fn parse_drafts(&self, mut bytes: &[u8]) -> Vec<Draft> {
        let mut drafts = vec![];
        while let Some(draft) = self.parse_draft(&mut bytes) {
            drafts.push(draft);
        }
        drafts
    }

    fn parse_draft(&self, bytes: &mut &[u8]) -> Option<Draft> {
        let mut part = || {
            let line = bytes.iter().position(|b| *b == b'\n')?;
            let size: usize = str::from_utf8(&bytes[..line]).ok()?.parse().ok()?;
            let (part, rest) = bytes[line + 1..].split_at_checked(size)?;
            *bytes = rest;
            Some(part)
        };
        let mut text = || String::from_utf8(part()?.to_vec()).ok();
        let (root, named) = (PathBuf::from(text()?), PathBuf::from(text()?));
        let path = RelPath::parse(&text()?).ok()?;
        let crlf = text()? == "crlf";
        let known = part()?.to_vec();
        let text = String::from_utf8(part()?.to_vec()).ok()?;
        if !root.is_absolute() || !named.is_absolute() || path == RelPath::root() {
            return None;
        }
        let file = Allowed::new(self.add(root, named), path, known, crlf);
        Some(Draft { file, text })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_back_what_it_writes_and_saving_checks_again() {
        let dir = std::env::temp_dir().join(format!("readtree-drafts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("project")).unwrap();
        let file = |name: &str| dir.join("project").join(name);
        let core = Core::default();
        let id = core.open(&dir.join("project")).unwrap();
        let allow = |name: &str, bytes: &[u8]| {
            fs::write(file(name), bytes).unwrap();
            core.allow(id, &RelPath::parse(name).unwrap()).unwrap().0
        };
        let draft = |file, text: &str| Draft {
            file,
            text: text.into(),
        };
        core.set_drafts(vec![
            draft(allow("a.txt", b"\xFF\xFEa\0\r\0\n\0"), "é\n12\nb"),
            draft(allow("b.txt", b"old"), ""),
        ]);

        let bytes = core.draft_bytes();
        let again = Core::default();
        let mut read = again.parse_drafts(&bytes);
        again.set_drafts(read.clone());
        assert_eq!(again.draft_bytes(), bytes);
        let names: Vec<_> = again.draft_files().iter().map(|f| f.1.name()).collect();
        assert_eq!(names, ["a.txt", "b.txt"]);
        assert_eq!(read[0].file.text().unwrap(), "a\r\n");

        // The encoding and the line endings are the ones of the file.
        fs::write(file("b.txt"), "other").unwrap();
        let mut save = |ix: usize| {
            let Draft { file, text } = &mut read[ix];
            again.save_file(file, text)
        };
        save(0).unwrap();
        let expected = "\u{feff}é\r\n12\r\nb".encode_utf16();
        let expected: Vec<_> = expected.flat_map(u16::to_le_bytes).collect();
        assert_eq!(fs::read(file("a.txt")).unwrap(), expected);
        assert_eq!(save(1), Err(Error::Changed));
        fs::remove_file(file("b.txt")).unwrap();
        assert_eq!(save(1), Err(Error::NotFound));

        assert!(again.keep_drafts(|_, path| path.name() == "b.txt"));
        assert!(!again.keep_drafts(|_, path| path.name() == "b.txt"));
        assert_eq!(again.draft_files().len(), 1);
        again.set_drafts(vec![]);
        assert!(again.draft_bytes().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_file_gives_only_what_is_whole() {
        let (one, two) = match cfg!(windows) {
            true => (r"C:\one", r"C:\two"),
            false => ("/one", "/two"),
        };
        let write = |parts: [&str; 6]| parts.map(|p| format!("{}\n{p}", p.len())).concat();
        let good = write([one, two, "a.txt", "", "old", "new"]);
        let read = |text: &str| Core::default().parse_drafts(text.as_bytes()).len();
        assert_eq!(read(&good.repeat(2)), 2);
        for size in 0..good.len() {
            assert_eq!(read(&good[..size]), 0, "{size}");
            assert_eq!(read(&(good.clone() + &good[..size])), 1, "{size}");
        }
        for bad in [
            write(["one", two, "a.txt", "", "", ""]),
            write([one, "two", "a.txt", "", "", ""]),
            write([one, two, "../a.txt", "", "", ""]),
            write([one, two, "", "", "", ""]),
            "-1\n".into(),
            format!("{}\n", usize::MAX),
            "???".into(),
        ] {
            assert_eq!(read(&bad), 0, "{bad}");
        }
    }
}
