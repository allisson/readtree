mod common;

use common::{TempDir, build, git, snapshot};
use readtree_core::{
    Core, Entry, Error, Group, Hit, ImageKind, Kind, LARGE_FILE_BYTES, MAX_FILE_BYTES, Progress,
    ProjectId, Query, RelPath, Versions,
};
use std::collections::BTreeMap;
use std::fs;
use std::thread::sleep;
use std::time::Duration;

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
        self.core
            .read(self.id, &RelPath::parse(path).unwrap(), false)
    }
    fn list(&self, path: &str) -> Result<Vec<Entry>, Error> {
        self.core.list(self.id, &RelPath::parse(path).unwrap())
    }
    /// Each hit as `path:line`, and how the search ended.
    fn search(&self, term: &str, match_case: bool) -> (Vec<String>, Progress) {
        self.search_for(Query {
            term: term.into(),
            match_case,
            regex: false,
        })
    }
    fn search_for(&self, query: Query) -> (Vec<String>, Progress) {
        self.search_in(query, "")
    }
    fn search_in(&self, query: Query, files: &str) -> (Vec<String>, Progress) {
        let search = self.core.search(self.id, query.clone(), files);
        let mut lines = vec![];
        for _ in 0..3000 {
            let (found, progress) = search.take();
            for file in found {
                let line = |h: Hit| format!("{}:{}", file.path, h.line + 1);
                lines.extend(file.hits.into_iter().map(line));
            }
            if progress.done {
                return (lines, progress);
            }
            sleep(Duration::from_millis(10));
        }
        panic!("{query:?} did not end");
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
            read += o.core.read(o.id, &entry.path, true).is_ok() as usize;
            let listed = o.core.list(o.id, &entry.path);
            assert_eq!(listed.is_ok(), entry.kind == Kind::Folder, "{entry:?}");
            if listed.is_ok() {
                folders.push(entry.path);
            }
        }
    }
    assert!(read >= 8, "only {read} files were read");
    assert_eq!(o.search("e", false).1.error, None);
    let after = snapshot(&o.dir.0);
    assert!(before.len() > 30 && before.keys().any(|p| p.ends_with(".git/index")));
    assert_eq!(before, after);
}

#[test]
fn lists_folders_first_and_says_what_each_link_is() {
    let o = open("list");
    let entries = o.list("").unwrap();
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names[..4], ["empty", "src", "untrusted", ".hidden"]);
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
        assert!(o.read(same).unwrap().starts_with("# Hello\n"), "{same}");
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
}

#[test]
fn an_image_shows_only_what_is_in_the_project() {
    let o = open("image");
    let image = |path: &str| o.core.image(o.id, &RelPath::parse(path).unwrap());
    let traps = image("traps.svg").unwrap();
    assert_eq!(traps.kind, ImageKind::Svg);
    let traps = String::from_utf8(traps.bytes).unwrap();
    assert!(traps.contains("#abcdef") && !traps.contains("#123456"));
    assert!(!traps.contains("<image"), "{traps}");
    // Its damage is after the size, so only who draws it finds out.
    assert_eq!(image("untrusted/damaged.png").unwrap().kind, ImageKind::Png);
    for (path, error) in [
        ("out-svg", Error::Outside),
        ("out-computer-file", Error::Outside),
        ("missing.png", Error::NotFound),
        ("src", Error::NotAFile),
        ("binary.bin", Error::Binary),
        ("untrusted/large.png", Error::LargeImage),
        #[cfg(unix)]
        ("pipe", Error::NotAFile),
        #[cfg(unix)]
        ("denied.txt", Error::NoPermission),
    ] {
        assert_eq!(image(path), Err(error), "{path}");
    }
}

#[test]
fn asks_before_a_large_file_and_refuses_a_huge_one() {
    let o = open("large");
    let path = o.dir.0.join("project/big.txt");
    let big = RelPath::parse("big.txt").unwrap();
    let read = |large| o.core.read(o.id, &big, large);

    fs::write(&path, vec![b'a'; LARGE_FILE_BYTES as usize]).unwrap();
    assert!(read(false).is_ok());
    fs::write(&path, vec![b'a'; LARGE_FILE_BYTES as usize + 1]).unwrap();
    assert_eq!(read(false), Err(Error::Large(LARGE_FILE_BYTES + 1)));
    let text = read(true).unwrap();
    assert_eq!(text.len() as u64, LARGE_FILE_BYTES + 1);

    // The rest of the file is zeros, but only its start is read.
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    for large in [false, true] {
        assert_eq!(read(large), Err(Error::TooLarge(MAX_FILE_BYTES + 1)));
    }
    // A binary file says so instead of asking.
    fs::write(&path, "a\0").unwrap();
    file.set_len(LARGE_FILE_BYTES + 1).unwrap();
    assert_eq!(read(false), Err(Error::Binary));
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

#[test]
fn searches_only_what_the_project_shows() {
    let o = open("search");
    let project = o.dir.0.join("project");
    let write = |name: &str, bytes: &[u8]| fs::write(project.join(name), bytes).unwrap();
    // Not through the links, which lead to the same file or outside.
    assert_eq!(o.search("hello", false).0, ["README.md:1"]);
    assert_eq!(o.search("hello", true).0, [""; 0]);
    assert_eq!(o.search("secret", false).0, [""; 0]);
    assert_eq!(o.search("", false).0, [""; 0]);

    write("empty/z.txt", b"NEEDLE\r\n\r\nneedle");
    write("src/b.txt", b"needle needle\n");
    write(".env", b"needle");
    write("a16.txt", b"\xFF\xFEn\0e\0e\0d\0l\0e\0");
    write("a.bin", b"needle\0");
    write("a8.txt", b"needle \xE1");
    let mut large = b"needle\n".repeat(1024 * 1024);
    write("large.txt", &large);
    large[0] = 0;
    write("large.bin", &large);
    write("out.log", b"needle");
    write(".gitignore", b"*.log\n");
    let (lines, progress) = o.search("Needle", false);
    // The order of the tree, on every run.
    let all = [
        "empty/z.txt:1",
        "empty/z.txt:3",
        "src/b.txt:1",
        ".env:1",
        "a16.txt:1",
    ];
    assert_eq!(lines, all);
    let unread = progress.unread;
    let expected = Progress {
        done: true,
        more: false,
        hits: 5,
        files: 4,
        large: 1,
        // `latin1.txt` too.
        encoding: 2,
        unread,
        no_files: false,
        error: None,
    };
    assert_eq!(progress, expected);
    // `denied.txt`. Windows has no such file, and the superuser reads it.
    assert!(unread <= 2, "{unread}");

    let regex = |term: &str| {
        o.search_for(Query {
            term: term.into(),
            match_case: true,
            regex: true,
        })
    };
    let lines = ["empty/z.txt:3", ".env:1", "a16.txt:1"];
    assert_eq!(regex(r"^n\w+$").0, lines);
    let error = Some(Error::InvalidPattern("unclosed group".into()));
    assert_eq!(regex("(").1.error, error);

    // Only in some files. The ones left out are not read, so they are not in the numbers either.
    let only = |files: &str| {
        let query = Query {
            term: "needle".into(),
            ..Query::default()
        };
        o.search_in(query, files)
    };
    let (lines, progress) = only(" .TXT  b");
    assert_eq!(lines, ["src/b.txt:1"]);
    assert_eq!((progress.large, progress.encoding), (0, 0));
    assert!(!progress.no_files);
    let (lines, progress) = only("8.txt");
    assert_eq!((lines.len(), progress.encoding), (0, 1));
    assert!(!progress.no_files);
    assert_eq!(only("src/b").0, ["src/b.txt:1"]);
    assert_eq!(only(r"src\b").0.len(), usize::from(cfg!(windows)));
    assert_eq!(only(" ").0, all);
    // It is not a pattern, and what Git ignores is still left out.
    for nothing in ["*.txt", "out.log", "src .env"] {
        let (lines, progress) = only(nothing);
        assert_eq!(lines, [""; 0]);
        assert!(progress.done && progress.no_files, "{nothing}");
    }
}

#[test]
fn a_search_stops_at_the_limit() {
    let o = open("search-limit");
    let project = o.dir.0.join("project");
    fs::write(project.join("a.txt"), "needle\n".repeat(1500)).unwrap();
    fs::write(project.join("b.txt"), "needle\n".repeat(500)).unwrap();
    let (lines, progress) = o.search("needle", true);
    assert_eq!((lines.len(), progress.more), (2000, false));
    fs::write(project.join("c.txt"), "needle\n").unwrap();
    let (lines, progress) = o.search("needle", true);
    assert_eq!((lines.len(), progress.more), (2000, true));
    assert_eq!((progress.hits, progress.files), (2000, 2));
}

#[test]
fn a_large_diff_asks_first() {
    let dir = TempDir::new("large-diff");
    let root = &dir.0;
    let write = |name: &str, content: &[u8]| fs::write(root.join(name), content).unwrap();
    git(root, &["init", "-q"]);
    git(root, &["config", "core.autocrlf", "false"]);
    write("a.bin", b"\0a");
    write("grown.txt", b"a\n");
    write("many.txt", b"");
    write("shrunk.bin", &vec![0; LARGE_FILE_BYTES as usize + 1]);
    git(root, &["add", "."]);
    let large = LARGE_FILE_BYTES + 1;
    // Without content, so that it takes no disk where the system allows it.
    fs::File::create(root.join("a.bin"))
        .unwrap()
        .set_len(large)
        .unwrap();
    write("grown.txt", &vec![b'a'; large as usize]);
    write("many.txt", "a\n".repeat(5_001).as_bytes());
    write("shrunk.bin", b"\0");

    let core = Core::default();
    let id = core.open_picked(root).unwrap();
    let diff = |name: &str, agreed: bool| {
        let file = RelPath::parse(name).unwrap();
        core.diff(
            id,
            Versions::Local(Group::Unstaged),
            &file,
            None,
            agreed,
            false,
        )
    };
    // Nobody agrees to open a file that has nothing to show.
    for (name, old, new) in [("a.bin", 2, large), ("shrunk.bin", large, 1)] {
        let not_text = diff(name, false).unwrap().not_text.unwrap();
        assert_eq!(not_text.why, Error::Binary);
        assert_eq!(
            (not_text.old_size, not_text.new_size),
            (Some(old), Some(new))
        );
    }
    assert_eq!(diff("grown.txt", false), Err(Error::Large(large)));
    let (added, removed) = (5_001, 0);
    let many = Err(Error::ManyChanges { added, removed });
    assert_eq!(diff("many.txt", false), many);
    let agreed = diff("many.txt", true).unwrap();
    assert_eq!(agreed.patch.lines().filter(|l| *l == "+a").count(), 5_001);
    write("many.txt", "a\n".repeat(5_000).as_bytes());
    assert!(diff("many.txt", false).is_ok());
}
