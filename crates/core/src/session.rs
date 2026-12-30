//! The open projects with their tabs, and the recent ones, kept for the next time the app opens
//! (docs/spec.md, P5 and P6).

use crate::settings::{app_file, read_text, write_text};
use crate::{Core, Error, ProjectId, RelPath};
use std::path::{Path, PathBuf};

/// How many closed projects it remembers.
const MAX_RECENT: usize = 10;

const FILE: &str = "session.txt";

/// A project in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: ProjectId,
    pub tabs: Vec<RelPath>,
    /// The tab on the screen, or zero without any.
    pub front: usize,
    /// The tab that the next file of the side panel takes.
    pub temporary: Option<usize>,
}

impl Opened {
    pub fn new(id: ProjectId) -> Self {
        Self {
            id,
            tabs: vec![],
            front: 0,
            temporary: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    /// In the order of the sidebar.
    pub projects: Vec<Opened>,
    /// The one on the screen.
    pub current: Option<usize>,
}

impl Core {
    /// Reads the last session. It does not look for the folders, which may be gone or slow to answer:
    /// [`Core::check`] does that. It depends on the settings: to start empty, what was open becomes recent,
    /// and only the projects with a draft open.
    pub fn load_session(&self) -> Session {
        let text = app_file(FILE).and_then(|f| read_text(&f));
        self.parse_session(&text.unwrap_or_default());
        *self.saved_session.lock().unwrap() = self.session_text();
        if !self.settings().resume {
            self.set_session(Session::default());
        }
        let mut session = self.session.lock().unwrap().0.clone();
        self.load_drafts(&mut session);
        self.set_session(session.clone());
        session
    }

    /// Changes it only in memory, and says if anything is different. [`Core::save`] writes it. A project
    /// that is no longer there becomes the most recent one.
    pub fn set_session(&self, session: Session) -> bool {
        let mut now = self.session.lock().unwrap();
        let (old, recent) = &mut *now;
        if *old == session {
            return false;
        }
        let open = |id| session.projects.iter().any(|p| p.id == id);
        let closed = old.projects.iter().map(|p| p.id);
        let all = closed.chain(recent.iter().copied()).filter(|&id| !open(id));
        *recent = all.take(MAX_RECENT).collect();
        *old = session;
        true
    }

    /// The projects closed before, the last one first.
    pub fn recent(&self) -> Vec<ProjectId> {
        self.session.lock().unwrap().1.clone()
    }

    pub(crate) fn save_session(&self) -> Result<(), Error> {
        let mut saved = self.saved_session.lock().unwrap();
        let text = self.session_text();
        if *saved != text {
            write_text(&app_file(FILE).ok_or(Error::NotFound)?, &text)?;
            *saved = text;
        }
        Ok(())
    }

    /// One `name = value` in each line. A tab belongs to the project above it.
    ///
    /// shortcut: a path with a line break, or that is not valid text, is left out. Escape them if
    /// someone has a project like that.
    fn session_text(&self) -> String {
        let now = self.session.lock().unwrap();
        let (session, recent) = &*now;
        let line = |name: &str, path: &Path| {
            let value = path.to_str().filter(|v| !v.contains(['\n', '\r']))?;
            Some(format!("{name} = {value}\n"))
        };
        let project = |name: &str, id| {
            let (root, named) = self.roots(id);
            // The real folder says if two names are the same project, without asking the disk.
            Some(line("real", &root)? + &line(name, &named)?)
        };
        let mut text = String::new();
        for (ix, open) in session.projects.iter().enumerate() {
            let name = match session.current == Some(ix) {
                true => "current",
                false => "open",
            };
            let Some(lines) = project(name, open.id) else {
                continue;
            };
            text += &lines;
            for (ix, tab) in open.tabs.iter().enumerate() {
                let name = if ix == open.front { "front" } else { "tab" };
                text.extend(line(name, tab.as_path()));
                if open.temporary == Some(ix) {
                    text.extend(line("temporary", tab.as_path()));
                }
            }
        }
        text.extend(recent.iter().filter_map(|&id| project("recent", id)));
        text
    }

    /// Leaves out what it does not understand.
    fn parse_session(&self, text: &str) {
        let (mut session, mut recent) = (Session::default(), vec![]);
        let mut real = None;
        // The project of the next tabs. A repeated one has none.
        let mut tabs_of: Option<usize> = None;
        for line in text.lines() {
            let Some((name, value)) = line.split_once(" = ") else {
                continue;
            };
            match name {
                "real" => real = Some(PathBuf::from(value)),
                "open" | "current" | "recent" => {
                    tabs_of = None;
                    let (root, named) = (real.take(), PathBuf::from(value));
                    let Some(root) = root.filter(|r| r.is_absolute() && named.is_absolute()) else {
                        continue;
                    };
                    let id = self.add(root, named);
                    if recent.contains(&id) || session.projects.iter().any(|p| p.id == id) {
                        continue;
                    }
                    if name == "recent" {
                        recent.push(id);
                        continue;
                    }
                    tabs_of = Some(session.projects.len());
                    if name == "current" {
                        session.current = tabs_of;
                    }
                    session.projects.push(Opened::new(id));
                }
                "tab" | "front" => {
                    let open = tabs_of.map(|ix| &mut session.projects[ix]);
                    let (Some(open), Ok(tab)) = (open, RelPath::parse(value)) else {
                        continue;
                    };
                    if tab == RelPath::root() || open.tabs.contains(&tab) {
                        continue;
                    }
                    if name == "front" {
                        open.front = open.tabs.len();
                    }
                    open.tabs.push(tab);
                }
                // After the tab with the same path. Version 0.9.0 does not know it, and keeps the tab.
                "temporary" => {
                    if let Some(open) = tabs_of.map(|ix| &mut session.projects[ix]) {
                        let mut tabs = open.tabs.iter();
                        open.temporary = tabs.position(|t| t.as_path() == Path::new(value));
                    }
                }
                _ => {}
            }
        }
        *self.session.lock().unwrap() = (session, recent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An absolute path in this system.
    fn at(name: &str) -> String {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        format!("{root}{name}")
    }

    #[test]
    fn reads_back_what_it_writes() {
        let core = Core::default();
        let add = |name: &str| core.add(at(name).into(), at(&format!("link to {name}")).into());
        let [one, two, three] = ["one", "two = 2", " three "].map(add);
        let tab = |path| RelPath::parse(path).unwrap();
        let mut session = Session {
            projects: vec![Opened::new(one), Opened::new(two), Opened::new(three)],
            current: Some(1),
        };
        session.projects[1].tabs = vec![tab("a.txt"), tab("src/b = c.rs"), tab(" d ")];
        session.projects[1].front = 1;
        assert!(core.set_session(session.clone()));
        assert!(!core.set_session(session.clone()));

        // The last one closed comes first, and one that opens again is not there.
        for gone in [two, one] {
            session.projects.retain(|p| p.id != gone);
            session.current = None;
            core.set_session(session.clone());
        }
        assert_eq!(core.recent(), [one, two]);
        session.projects.push(Opened {
            id: two,
            tabs: vec![tab("a.txt"), tab("src/b = c.rs")],
            front: 1,
            temporary: Some(0),
        });
        session.current = Some(1);
        core.set_session(session);
        assert_eq!(core.recent(), [one]);

        let text = core.session_text();
        let again = Core::default();
        again.parse_session(&text);
        assert_eq!(again.session_text(), text);
        let now = again.session.lock().unwrap().0.clone();
        assert_eq!(now.current, Some(1));
        assert_eq!(now.projects[1].front, 1);
        assert_eq!(now.projects[1].temporary, Some(0));
        assert_eq!(now.projects[1].tabs, [tab("a.txt"), tab("src/b = c.rs")]);
        assert_eq!(again.name(now.projects[0].id), " three ");
        assert_eq!(again.folder(again.recent()[0]), at("link to one"));
    }

    #[test]
    fn remembers_a_limited_number() {
        let core = Core::default();
        for n in 0..MAX_RECENT + 5 {
            let id = core.add(at(&n.to_string()).into(), at("x").into());
            core.set_session(Session {
                projects: vec![Opened::new(id)],
                current: Some(0),
            });
        }
        let names: Vec<_> = core.recent().iter().map(|&id| core.name(id)).collect();
        assert_eq!(names.len(), MAX_RECENT);
        assert_eq!(names[0], (MAX_RECENT + 3).to_string());
    }

    #[test]
    fn leaves_out_what_it_does_not_understand() {
        let (one, two) = (at("one"), at("two"));
        let core = Core::default();
        core.parse_session(&format!(
            "tab = early.txt\nopen = {one}\nreal = one\nopen = {one}\n???\n\
             real = {one}\ncurrent = {one}\ntab = ../out.txt\ntab = /etc/passwd\ntab = \n\
             tab = a.txt\nfront = a.txt\nother = 1\ntab = b.txt\n\
             real = {one}\nopen = {two}\ntab = again.txt\n\
             real = {two}\nrecent = {two}\ntab = recent.txt\nreal = {two}"
        ));
        let (session, recent) = core.session.lock().unwrap().clone();
        assert_eq!(session.projects.len(), 1);
        let tabs: Vec<_> = session.projects[0]
            .tabs
            .iter()
            .map(|t| t.to_string())
            .collect();
        assert_eq!(tabs, ["a.txt", "b.txt"]);
        assert_eq!((session.projects[0].front, session.current), (0, Some(0)));
        assert_eq!(recent.len(), 1);
    }

    /// Saying no to one path never mixes its tabs with the ones of the project above it.
    #[cfg(target_os = "linux")]
    #[test]
    fn leaves_out_a_path_that_is_not_text() {
        use std::os::unix::ffi::OsStringExt;
        let core = Core::default();
        let good = core.add("/good".into(), "/good".into());
        let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/\xff".to_vec()));
        let mut bad = Opened::new(core.add(odd.clone(), odd));
        bad.tabs = vec![RelPath::parse("a.txt").unwrap()];
        core.set_session(Session {
            projects: vec![Opened::new(good), bad],
            current: Some(1),
        });
        assert_eq!(core.session_text(), "real = /good\nopen = /good\n");
    }
}
