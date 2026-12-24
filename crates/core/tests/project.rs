mod common;

use common::{TempDir, build, snapshot};
use readtree_core::{Core, Entry, Error, Kind, ProjectId, RelPath};
use std::collections::BTreeMap;
use std::fs;

struct Opened {
    core: Core,
    id: ProjectId,
    dir: TempDir,
}

fn open(name: &str) -> Opened {
    let dir = TempDir::new(name);
    let core = Core::default();
    let id = core.open_picked(&build(&dir.0)).unwrap();
    Opened { core, id, dir }
}

impl Opened {
    fn read(&self, path: &str) -> Result<String, Error> {
        self.core.read(self.id, &RelPath::parse(path).unwrap())
    }
    fn list(&self, path: &str) -> Result<Vec<Entry>, Error> {
        self.core.list(self.id, &RelPath::parse(path).unwrap())
    }
}

#[test]
fn reading_everything_changes_nothing() {
    let o = open("read-only");
    let before = snapshot(&o.dir.0);
    let (mut folders, mut read) = (vec![RelPath::root()], 0);
    while let Some(folder) = folders.pop() {
        for entry in o.core.list(o.id, &folder).unwrap() {
            // Asks for the wrong thing too: a folder as a file, and a file as a folder.
            read += o.core.read(o.id, &entry.path).is_ok() as usize;
            let listed = o.core.list(o.id, &entry.path);
            assert_eq!(listed.is_ok(), entry.kind == Kind::Folder, "{entry:?}");
            if listed.is_ok() {
                folders.push(entry.path);
            }
        }
    }
    assert!(read >= 8, "only {read} files were read");
    let after = snapshot(&o.dir.0);
    assert!(before.len() > 30 && before.keys().any(|p| p.ends_with(".git/index")));
    assert_eq!(before, after);
}

#[test]
fn lists_folders_first_and_says_what_each_link_is() {
    let o = open("list");
    let entries = o.list("").unwrap();
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names[..3], ["empty", "src", ".hidden"]);
    assert!(!names.contains(&".git"));
    let kinds: BTreeMap<_, _> = entries.iter().map(|e| (e.name.as_str(), e.kind)).collect();
    for (name, kind) in [
        ("README.md", Kind::File),
        ("link-file", Kind::LinkToFile),
        ("link-dots", Kind::LinkToFile),
        ("link-absolute", Kind::LinkToFile),
        ("link-through-folder", Kind::LinkToFile),
        ("link-folder", Kind::LinkToFolder),
        ("link-self", Kind::LinkToFolder),
        ("link-broken", Kind::LinkBroken),
        ("cycle-a", Kind::LinkBroken),
        ("out-relative", Kind::LinkOutside),
        ("out-absolute", Kind::LinkOutside),
        ("out-folder", Kind::LinkOutside),
        ("out-computer-file", Kind::LinkOutside),
        ("out-computer-folder", Kind::LinkOutside),
        #[cfg(unix)]
        ("pipe", Kind::Special),
    ] {
        assert_eq!(kinds[name], kind, "{name}");
    }
}

#[test]
fn reads_only_what_is_in_the_project() {
    let o = open("read");
    for same in ["README.md", "link-file", "link-dots", "link-absolute"] {
        assert_eq!(o.read(same).unwrap(), "# Hello\n", "{same}");
    }
    assert_eq!(o.read("utf16.txt").unwrap(), "ab");
    let out = Err(Error::Outside);
    for path in [
        "out-relative",
        "out-absolute",
        "out-folder/secret.txt",
        "out-computer-file",
        "out-computer-folder/file",
    ] {
        assert_eq!(o.read(path), out, "{path}");
    }
    assert_eq!(o.read("cycle-a"), Err(Error::LinkCycle));
    assert_eq!(o.read("link-broken"), Err(Error::NotFound));
    assert_eq!(o.read("src"), Err(Error::NotAFile));
    assert_eq!(o.read("binary.bin"), Err(Error::Binary));
    assert_eq!(o.read("latin1.txt"), Err(Error::UnsupportedEncoding));
    #[cfg(unix)]
    {
        assert_eq!(o.read("pipe"), Err(Error::NotAFile));
        assert_eq!(o.read("denied.txt"), Err(Error::NoPermission));
    }
    let big = o.dir.0.join("project/big.txt");
    fs::File::create(big)
        .unwrap()
        .set_len(readtree_core::MAX_FILE_BYTES + 1)
        .unwrap();
    assert!(matches!(o.read("big.txt"), Err(Error::TooLarge(_))));
}

#[test]
fn opens_a_folder_once_and_refuses_the_rest() {
    let o = open("open");
    let project = o.dir.0.join("project");
    assert_eq!(o.core.open_picked(&project.join("src/..")), Ok(o.id));
    assert_eq!(o.core.name(o.id), "project");
    assert_ne!(o.core.open_picked(&project.join("src")).unwrap(), o.id);
    assert_eq!(
        o.core.open_picked(&project.join("README.md")),
        Err(Error::NotAFolder)
    );
    assert_eq!(
        o.core.open_picked(&project.join("gone")),
        Err(Error::NotFound)
    );
}
