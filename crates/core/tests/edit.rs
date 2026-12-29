//! Saving a file that the person allowed (docs/spec.md, section 4.10).

mod common;

use common::{TempDir, build, link, snapshot};
use readtree_core::{Allowed, Core, Error, MAX_EDITED_BYTES, ProjectId, RelPath};
use std::fs;
use std::path::PathBuf;

struct Opened {
    core: Core,
    id: ProjectId,
    project: PathBuf,
    dir: TempDir,
}

fn open(name: &str) -> Opened {
    let dir = TempDir::new(name);
    let core = Core::default();
    let project = build(&dir.0);
    let id = core.open_picked(&project).unwrap();
    Opened {
        core,
        id,
        project,
        dir,
    }
}

impl Opened {
    fn allow(&self, path: &str) -> Result<(Allowed, String), Error> {
        self.core.allow(self.id, &RelPath::parse(path).unwrap())
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        fs::write(self.project.join(path), bytes).unwrap();
    }
    fn bytes(&self, path: &str) -> Vec<u8> {
        fs::read(self.project.join(path)).unwrap()
    }
}

#[test]
fn only_the_saved_file_changes() {
    let o = open("edit-one");
    let before = snapshot(&o.dir.0);
    let (mut file, text) = o.allow("README.md").unwrap();
    o.core.save_file(&mut file, &text).unwrap();
    // Allowing writes nothing, and neither does saving the same text.
    assert_eq!(snapshot(&o.dir.0), before);

    let new = text.replacen("Hello", "Olá", 1);
    o.core.save_file(&mut file, &new).unwrap();
    assert_eq!(o.bytes("README.md"), new.as_bytes());
    let mut after = snapshot(&o.dir.0);
    let mut before = before;
    let saved = before.keys().find(|p| p.ends_with("project/README.md"));
    let saved = saved.unwrap().clone();
    assert_ne!(before.remove(&saved), after.remove(&saved));
    assert_eq!(before, after);

    // Shorter than before. The other name of the same file shows that no new file took its place.
    fs::hard_link(o.project.join("README.md"), o.project.join("same.md")).unwrap();
    o.core.save_file(&mut file, "a").unwrap();
    assert_eq!(o.bytes("same.md"), b"a");
}

#[test]
fn saving_keeps_the_encoding_and_the_line_endings() {
    let o = open("edit-bytes");
    for (old, text, new) in [
        (&b"a\nb"[..], "a\nx\nb", &b"a\nx\nb"[..]),
        (b"a\r\nb", "a\nx\r\nb", b"a\r\nx\r\nb"),
        // Both kinds: each line stays as it is.
        (b"a\r\nb\n", "a\r\nx\nb\n", b"a\r\nx\nb\n"),
        (b"a", "a\nb ", b"a\nb "),
        (b"\xEF\xBB\xBFa", "é", b"\xEF\xBB\xBF\xC3\xA9"),
        (b"\xFF\xFEa\0", "á", b"\xFF\xFE\xE1\0"),
        (b"\xFE\xFF\0a\0\r\0\n", "a\nb", b"\xFE\xFF\0a\0\r\0\n\0b"),
        (b"\xFF\xFEa\0", "", b"\xFF\xFE"),
    ] {
        o.write("a.txt", old);
        let (mut file, _) = o.allow("a.txt").unwrap();
        o.core.save_file(&mut file, text).unwrap();
        assert_eq!(o.bytes("a.txt"), new, "{old:?}");
    }

    // The lines were all CRLF when the file was allowed, even if none is left in between.
    o.write("a.txt", b"a\r\nb");
    let (mut file, _) = o.allow("a.txt").unwrap();
    o.core.save_file(&mut file, "a").unwrap();
    o.core.save_file(&mut file, "a\nb").unwrap();
    assert_eq!(o.bytes("a.txt"), b"a\r\nb");

    // It would not open again.
    assert_eq!(o.core.save_file(&mut file, "a\0"), Err(Error::Binary));
    assert_eq!(o.bytes("a.txt"), b"a\r\nb");
}

#[test]
fn a_change_on_the_disk_is_not_lost() {
    let o = open("edit-changed");
    let (mut file, _) = o.allow("README.md").unwrap();
    o.write("README.md", b"other");
    for _ in 0..2 {
        assert_eq!(o.core.save_file(&mut file, "mine"), Err(Error::Changed));
    }
    assert_eq!(o.bytes("README.md"), b"other");

    // Saving over is only for the version that the person knows about.
    let (mut file, text) = o.allow("README.md").unwrap();
    assert_eq!(text, "other");
    o.write("README.md", b"another");
    assert_eq!(o.core.save_file(&mut file, "mine"), Err(Error::Changed));
    let (mut file, _) = o.allow("README.md").unwrap();
    o.core.save_file(&mut file, "mine").unwrap();
    assert_eq!(o.bytes("README.md"), b"mine");

    fs::remove_file(o.project.join("README.md")).unwrap();
    let gone = o.core.save_file(&mut file, "again");
    assert_eq!(gone, Err(Error::NotFound));
    assert!(!o.project.join("README.md").exists());

    // The file became a link after it was allowed.
    o.write("a.txt", b"a");
    let (mut file, _) = o.allow("a.txt").unwrap();
    fs::remove_file(o.project.join("a.txt")).unwrap();
    o.write("b.txt", b"a");
    link("b.txt", &o.project.join("a.txt"), false);
    let linked = o.core.save_file(&mut file, "new");
    assert_eq!(linked, Err(Error::NeverEdited));
    assert_eq!(o.bytes("b.txt"), b"a");
}

#[test]
fn what_must_not_change_is_refused() {
    let o = open("edit-refused");
    o.write("huge.txt", &vec![b'a'; MAX_EDITED_BYTES as usize + 1]);
    o.write("largest.txt", &vec![b'a'; MAX_EDITED_BYTES as usize]);
    let denied = o.project.join("only-read.txt");
    fs::write(&denied, "a").unwrap();
    let mut only_read = fs::metadata(&denied).unwrap().permissions();
    only_read.set_readonly(true);
    fs::set_permissions(&denied, only_read).unwrap();
    let before = snapshot(&o.dir.0);
    for (path, error) in [
        (".git/config", Error::NeverEdited),
        ("link-file", Error::NeverEdited),
        ("link-absolute", Error::NeverEdited),
        ("out-relative", Error::Outside),
        ("out-folder/secret.txt", Error::Outside),
        ("out-computer-file", Error::Outside),
        ("link-broken", Error::NotFound),
        ("missing.txt", Error::NotFound),
        ("", Error::NotAFile),
        ("src", Error::NotAFile),
        ("binary.bin", Error::Binary),
        ("latin1.txt", Error::UnsupportedEncoding),
        ("huge.txt", Error::TooLargeToEdit(MAX_EDITED_BYTES + 1)),
        ("only-read.txt", Error::NotWritable),
        #[cfg(unix)]
        ("pipe", Error::NotAFile),
        #[cfg(unix)]
        ("denied.txt", Error::NoPermission),
    ] {
        assert_eq!(o.allow(path).unwrap_err(), error, "{path}");
    }
    // Only a system that ignores case finds it.
    let shouted = o.allow(".GIT/config").unwrap_err();
    assert!(matches!(shouted, Error::NeverEdited | Error::NotFound));
    // The person may open the folder of the repository itself.
    let id = o.core.open_picked(&o.project.join(".git")).unwrap();
    let config = RelPath::parse("config").unwrap();
    let inside = o.core.allow(id, &config).unwrap_err();
    assert_eq!(inside, Error::NeverEdited);
    assert!(o.allow("largest.txt").is_ok());
    assert_eq!(snapshot(&o.dir.0), before);
}

/// The test starts itself again, in a shell that limits the size of the files, as a full disk would.
#[cfg(unix)]
#[test]
fn a_save_that_stops_in_the_middle_can_be_tried_again() {
    const NAME: &str = "a_save_that_stops_in_the_middle_can_be_tried_again";
    if std::env::var_os("READTREE_SMALL_DISK").is_none() {
        let limited = r#"trap '' XFSZ; ulimit -f 8; exec "$0" --exact "$1""#;
        let status = std::process::Command::new("sh")
            .args(["-c", limited])
            .arg(std::env::current_exe().unwrap())
            .arg(NAME)
            .env("READTREE_SMALL_DISK", "1")
            .status();
        assert!(status.unwrap().success());
        return;
    }
    let dir = TempDir::new("edit-incomplete");
    let path = dir.0.join("a.txt");
    fs::write(&path, "old").unwrap();
    let core = Core::default();
    let id = core.open_picked(&dir.0).unwrap();
    let name = RelPath::parse("a.txt").unwrap();
    let (mut file, _) = core.allow(id, &name).unwrap();
    let stopped = core.save_file(&mut file, &"é".repeat(100_000));
    assert!(matches!(stopped, Err(Error::Incomplete(_))), "{stopped:?}");
    core.save_file(&mut file, "new").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "new");
}
