//! One small repository for each Git case of the spec (section 4.4), and what the real Git says of it.

use crate::common::{git, link};
use readtree_core::{ChangeKind, ChangedFile};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

pub struct Repo {
    pub name: &'static str,
    /// The folder to open. It can be below the root of the repository.
    pub folder: PathBuf,
    /// What the reference command must say, so that a repository that lost its case is noticed.
    pub changes: Vec<&'static str>,
}

/// Does what the LFS program does when Git reads a file: it gives the pointer, not the content.
const LFS: &str = r#"f=$(mktemp); cat > "$f"
if head -c 40 "$f" | grep -q '^version https://git-lfs'; then cat "$f"; else
hash=$( (sha256sum < "$f" || shasum -a 256 < "$f") 2> /dev/null | cut -c 1-64)
printf 'version https://git-lfs.github.com/spec/v1\noid sha256:%s\nsize %d\n' "$hash" "$(wc -c < "$f")"
fi; rm "$f""#;

fn write(dir: &Path, name: &str, bytes: impl AsRef<[u8]>) {
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

/// With another date, the index does not say if the file changed, and its content must be compared.
fn touch(dir: &Path, name: &str) {
    let file = File::options().write(true).open(dir.join(name)).unwrap();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    file.set_modified(date).unwrap();
}

fn commit(dir: &Path) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "c"]);
}

/// The path as an address that Git clones from. On Windows, the path does not start with `/`.
fn address(path: &Path) -> String {
    let path = path.to_str().unwrap().replace('\\', "/");
    format!("file:///{}", path.trim_start_matches('/'))
}

/// Git itself writes `a.txt`, so the index has its size with CRLF. With another size, older versions of
/// Git, such as 2.47, say that a file changed without a look at its content.
fn checkout_crlf(dir: &Path) {
    fs::remove_file(dir.join("a.txt")).unwrap();
    git(dir, &["checkout", "-q", "--", "a.txt"]);
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"one\r\ntwo\r\n");
    touch(dir, "a.txt");
}

fn utf16(text: &str) -> Vec<u8> {
    let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
}

/// Changes the environment, so the test must be the only one of its process.
pub fn build(base: &Path) -> Vec<Repo> {
    // The one of the system turns on CRLF, as Git for Windows does. Only `crlf-system` accepts it.
    write(base, "system", "[core]\nautocrlf = true\n");
    write(base, "global", "[protocol \"file\"]\nallow = always\n");
    // SAFETY: before any thread of the test, see above.
    unsafe {
        std::env::set_var("GIT_CONFIG_SYSTEM", base.join("system"));
        std::env::set_var("GIT_CONFIG_GLOBAL", base.join("global"));
    }
    git(base, &["config", "--global", "filter.lfs.clean", LFS]);

    let mut all = vec![];
    let mut add = |name, folder: &Path, changes: &[&'static str]| {
        all.push(Repo {
            name,
            folder: folder.to_path_buf(),
            changes: changes.to_vec(),
        })
    };
    let empty = |name: &str, options: &[&str]| {
        let dir = base.join(name);
        fs::create_dir(&dir).unwrap();
        git(&dir, &[&["init", "-q", "-b", "main"], options].concat());
        git(&dir, &["config", "core.autocrlf", "false"]);
        dir
    };
    let repo = |name: &str, files: &[(&str, &[u8])]| {
        let dir = empty(name, &[]);
        for (name, bytes) in files {
            write(&dir, name, bytes);
        }
        commit(&dir);
        dir
    };
    let text: &[(&str, &[u8])] = &[
        ("a.txt", b"one\ntwo\n"),
        ("b.txt", b"b\n"),
        ("dir/c.txt", b"c\n"),
    ];

    for (name, options) in [
        ("sha1", &[][..]),
        ("sha256", &["--object-format=sha256"]),
        ("reftable", &["--ref-format=reftable"]),
        (
            "sha256-reftable",
            &["--object-format=sha256", "--ref-format=reftable"],
        ),
    ] {
        let dir = empty(name, options);
        for (name, bytes) in text {
            write(&dir, name, bytes);
        }
        commit(&dir);
        // The newest table hides a branch that an older one has.
        git(&dir, &["branch", "gone"]);
        git(&dir, &["branch", "feature/ção"]);
        git(&dir, &["tag", "-a", "-m", "One", "v1"]);
        git(&dir, &["pack-refs", "--all"]);
        git(&dir, &["branch", "-q", "-D", "gone"]);
        git(&dir, &["tag", "v2/ção"]);
        git(&dir, &["branch", "feature/new"]);
        write(&dir, "a.txt", "one\nTWO\n");
        fs::remove_file(dir.join("b.txt")).unwrap();
        write(&dir, "dir/c.txt", "staged\n");
        write(&dir, "added.txt", "a\n");
        git(&dir, &["add", "dir/c.txt", "added.txt"]);
        write(&dir, "dir/c.txt", "both\n");
        write(&dir, "new folder/ção.txt", "n\n");
        write(&dir, ".gitignore", "ignored\n");
        write(&dir, "ignored", "x\n");
        let changes = [
            "staged A added.txt",
            "staged M dir/c.txt",
            "unstaged D b.txt",
            "unstaged M a.txt",
            "unstaged M dir/c.txt",
            "unstaged U .gitignore",
            "unstaged U new folder/ção.txt",
        ];
        add(name, &dir, &changes);
    }

    let dir = empty("no-commits", &[]);
    write(&dir, "staged.txt", "s\n");
    write(&dir, "later.txt", "l\n");
    git(&dir, &["add", "staged.txt"]);
    // Git knows the file, and not yet its content.
    git(&dir, &["add", "-N", "later.txt"]);
    write(&dir, "new.txt", "n\n");
    let changes = [
        "staged A staged.txt",
        "unstaged A later.txt",
        "unstaged U new.txt",
    ];
    add("no-commits", &dir, &changes);

    let dir = repo("conflict", text);
    git(&dir, &["switch", "-q", "-c", "other"]);
    write(&dir, "a.txt", "other\n");
    write(&dir, "both.txt", "other\n");
    git(&dir, &["rm", "-q", "b.txt"]);
    commit(&dir);
    git(&dir, &["switch", "-q", "main"]);
    write(&dir, "a.txt", "main\n");
    write(&dir, "both.txt", "main\n");
    write(&dir, "b.txt", "changed\n");
    commit(&dir);
    let mut merge = Command::new("git");
    merge.args(["-c", "user.name=t", "-c", "user.email=t@t", "merge"]);
    let merge = merge.arg("other").current_dir(&dir).output().unwrap();
    assert_eq!(merge.status.code(), Some(1), "the merge has a conflict");
    let changes = [
        "conflict C a.txt",
        "conflict C b.txt",
        "conflict C both.txt",
    ];
    add("conflict", &dir, &changes);

    // The maintenance that Git does by itself leaves one more folder among the objects.
    let dir = repo("maintained", text);
    git(&dir, &["commit-graph", "write", "--split", "--reachable"]);
    assert!(dir.join(".git/objects/info/commit-graphs").is_dir());
    write(&dir, "a.txt", "x\n");
    add("maintained", &dir, &["unstaged M a.txt"]);

    let dir = repo("rename", text);
    git(&dir, &["mv", "a.txt", "z.txt"]);
    fs::rename(dir.join("b.txt"), dir.join("y.txt")).unwrap();
    let changes = [
        "staged R a.txt -> z.txt",
        "unstaged D b.txt",
        "unstaged U y.txt",
    ];
    add("rename", &dir, &changes);

    let long = |name: &str| -> String { (0..20).map(|n| format!("{name} {n}\n")).collect() };
    let to = |dir: &Path, from: &str, to: &str| {
        let to = dir.join(to);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::rename(dir.join(from), to).unwrap();
    };
    // Few in each repository, because the window of the tests may be small.
    let dir = empty("renames folder", &[]);
    for name in ["edited", "same", "half", "crlf", "outside", "known"] {
        write(&dir, &format!("dir/{name}.txt"), long(name));
    }
    commit(&dir);
    to(&dir, "dir/edited.txt", "dir/new/edited.txt");
    write(&dir, "dir/new/edited.txt", long("edited") + "one more\n");
    to(&dir, "dir/same.txt", "dir/other name.txt");
    fs::remove_file(dir.join("dir/half.txt")).unwrap();
    let less = long("half")[..80].to_string() + &long("x");
    write(&dir, "dir/not half.txt", less);
    to(&dir, "dir/crlf.txt", "dir/lf.txt");
    write(&dir, "dir/lf.txt", long("crlf").replace('\n', "\r\n"));
    to(&dir, "dir/outside.txt", "outside.txt");
    git(&dir, &["add", "-A"]);
    to(&dir, "dir/known.txt", "dir/known by name.txt");
    git(&dir, &["add", "-N", "dir/known by name.txt"]);
    let changes = [
        "staged A not half.txt",
        "staged D half.txt",
        "staged D outside.txt",
        "staged R crlf.txt -> lf.txt",
        "staged R edited.txt -> new/edited.txt",
        "staged R same.txt -> other name.txt",
        "unstaged R known.txt -> known by name.txt",
    ];
    add("renames folder", &dir.join("dir"), &changes);

    // Two files with the same content, and another one with the same name.
    let dir = repo(
        "renames",
        &[
            ("empty.txt", b""),
            ("a.bin", &[&[0, 13, 10][..], &[7; 500]].concat()),
            ("one/twin.txt", b"twin\n"),
            ("two/twin.txt", b"twin\n"),
            ("again.txt", long("again").as_bytes()),
        ],
    );
    to(&dir, "empty.txt", "still empty.txt");
    to(&dir, "a.bin", "b.bin");
    write(&dir, "b.bin", [&[0, 13, 10][..], &[7; 520]].concat());
    to(&dir, "one/twin.txt", "three/other.txt");
    to(&dir, "two/twin.txt", "three/twin.txt");
    to(&dir, "again.txt", "then.txt");
    git(&dir, &["add", "-A"]);
    // It changes once more after that.
    write(&dir, "then.txt", long("again") + "last\n");
    let changes = [
        "staged R a.bin -> b.bin",
        "staged R again.txt -> then.txt",
        "staged R empty.txt -> still empty.txt",
        "staged R one/twin.txt -> three/other.txt",
        "staged R two/twin.txt -> three/twin.txt",
        "unstaged M then.txt",
    ];
    add("renames", &dir, &changes);

    let source = repo("submodule-source", text);
    let dir = repo("submodule", text);
    for name in ["moved", "dirty", "absent"] {
        git(
            &dir,
            &["submodule", "--quiet", "add", &address(&source), name],
        );
    }
    commit(&dir);
    git(&dir, &["submodule", "--quiet", "deinit", "absent"]);
    git(
        &dir.join("moved"),
        &["commit", "-q", "--allow-empty", "-m", "2"],
    );
    write(&dir, "dirty/a.txt", "x\n");
    write(&dir, "dirty/new.txt", "x\n");
    add("submodule", &dir, &["unstaged M moved"]);

    let dir = repo("subfolder", text);
    write(&dir, "a.txt", "outside\n");
    write(&dir, "dir/c.txt", "x\n");
    write(&dir, "dir/new.txt", "n\n");
    // Its name only starts like the one of the open folder.
    write(&dir, "directory/new.txt", "n\n");
    write(&dir, "dir/deep/new.txt", "n\n");
    let changes = [
        "unstaged M c.txt",
        "unstaged U deep/new.txt",
        "unstaged U new.txt",
    ];
    add("subfolder", &dir.join("dir"), &changes);
    add(
        "deep subfolder",
        &dir.join("dir/deep"),
        &["unstaged U new.txt"],
    );

    let dir = repo("worktree-main", text);
    let tree = base.join("worktree");
    let path = tree.to_str().unwrap();
    git(&dir, &["worktree", "add", "-q", "-b", "other", path]);
    write(&tree, "a.txt", "x\n");
    write(&tree, "new.txt", "n\n");
    git(&tree, &["add", "new.txt"]);
    let changes = ["staged A new.txt", "unstaged M a.txt"];
    add("worktree", &tree, &changes);
    add("worktree-main", &dir, &[]);

    let dir = repo("permission", text);
    git(&dir, &["update-index", "--chmod=+x", "b.txt"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in ["a.txt", "b.txt"] {
            let executable = fs::Permissions::from_mode(0o755);
            fs::set_permissions(dir.join(name), executable).unwrap();
        }
    }
    // Windows has no such permission, and there Git looks only at the index.
    let changes = ["staged M b.txt", "unstaged M a.txt"];
    add("permission", &dir, &changes[..1 + usize::from(cfg!(unix))]);

    let dir = repo("type", text);
    git(&dir, &["config", "core.symlinks", "true"]);
    for name in ["b.txt", "dir/c.txt"] {
        fs::remove_file(dir.join(name)).unwrap();
        link("a.txt", &dir.join(name), false);
    }
    git(&dir, &["add", "dir/c.txt"]);
    add("type", &dir, &["staged T dir/c.txt", "unstaged T b.txt"]);

    // Without permission to create links, Git on Windows writes the target of each one in a file.
    let dir = repo("link-as-text", text);
    git(&dir, &["config", "core.symlinks", "false"]);
    write(&dir, "same", "a.txt");
    write(&dir, "changed", "a.txt");
    let hash = String::from_utf8(git(&dir, &["hash-object", "-w", "same"])).unwrap();
    for name in ["same", "changed"] {
        let entry = format!("120000,{},{name}", hash.trim());
        git(&dir, &["update-index", "--add", "--cacheinfo", &entry]);
    }
    git(&dir, &["commit", "-q", "-m", "links"]);
    write(&dir, "changed", "b.txt");
    add("link-as-text", &dir, &["unstaged M changed"]);

    for (name, option) in [
        ("crlf", &["config", "core.autocrlf", "true"][..]),
        ("crlf-system", &["config", "--unset", "core.autocrlf"]),
    ] {
        let dir = repo(name, text);
        git(&dir, option);
        checkout_crlf(&dir);
        write(&dir, "b.txt", "changed\r\n");
        add(name, &dir, &["unstaged M b.txt"]);
    }
    let dir = repo("crlf-attribute", text);
    write(&dir, ".gitattributes", "a.txt text eol=crlf\n");
    commit(&dir);
    checkout_crlf(&dir);
    write(&dir, "b.txt", "b\r\n");
    add("crlf-attribute", &dir, &["unstaged M b.txt"]);

    let rules = "*.bin filter=lfs diff=lfs merge=lfs -text\n";
    let dir = repo(
        "lfs",
        &[
            (".gitattributes", rules.as_bytes()),
            ("downloaded.bin", b"d\0\n"),
            ("changed.bin", b"c\0\n"),
            ("pointer.bin", b"p\0\n"),
        ],
    );
    let pointer = git(&dir, &["show", "HEAD:pointer.bin"]);
    // The SHA-256 hash of the three bytes, as in a real pointer.
    let expected = "version https://git-lfs.github.com/spec/v1\noid sha256:d6229e8cea4edb699b54501aef8d05a73ceeef9341a6d239b150b0a784d87b49\nsize 3\n";
    assert_eq!(String::from_utf8_lossy(&pointer), expected);
    write(&dir, "pointer.bin", pointer);
    // As after a clone without the LFS program: the index has the size of the pointer.
    git(&dir, &["add", "pointer.bin"]);
    // The same size, so only the hash tells.
    write(&dir, "changed.bin", b"C\0\n");
    touch(&dir, "downloaded.bin");
    touch(&dir, "pointer.bin");
    add("lfs", &dir, &["unstaged M changed.bin"]);

    // The app does not run the filter. It cannot compare the last two, and says so (docs/spec.md, 4.4).
    let dir = empty("filter", &[]);
    git(&dir, &["config", "filter.upper.clean", "tr a-z A-Z"]);
    write(&dir, ".gitattributes", "*.up filter=upper\n");
    for name in ["same.up", "touched.up", "changed.up"] {
        write(&dir, name, "text\n");
    }
    commit(&dir);
    touch(&dir, "touched.up");
    write(&dir, "changed.up", "other\n");
    add("filter", &dir, &["unstaged M changed.up"]);

    let rules = "*.txt text working-tree-encoding=UTF-16\n";
    let old = utf16("olá\nx\n");
    let dir = repo(
        "encoding",
        &[
            (".gitattributes", rules.as_bytes()),
            ("same.txt", &old),
            ("changed.txt", &old),
        ],
    );
    touch(&dir, "same.txt");
    write(&dir, "changed.txt", utf16("olá\ny\n"));
    add("encoding", &dir, &["unstaged M changed.txt"]);

    let source = repo("partial-source", text);
    git(&source, &["config", "uploadpack.allowFilter", "true"]);
    let dir = base.join("partial");
    let address = address(&source);
    let clone = ["clone", "-q", "-c", "core.autocrlf=false", "--no-checkout"];
    let clone = [&clone[..], &["--filter=blob:none", &address, "partial"]].concat();
    git(base, &clone);
    git(&dir, &["reset", "-q"]);
    write(&dir, "a.txt", "changed\n");
    write(&dir, "b.txt", "b\n");
    let changes = ["unstaged D dir/c.txt", "unstaged M a.txt"];
    add("partial", &dir, &changes);
    // The content of the three files is missing, or this is not a partial clone.
    let missing = ["rev-list", "--objects", "--missing=print", "HEAD"];
    let missing = String::from_utf8(git(&dir, &missing)).unwrap();
    assert_eq!(missing.lines().filter(|l| l.starts_with('?')).count(), 3);

    for (name, option) in [
        ("sparse", "--no-sparse-index"),
        ("sparse-index", "--sparse-index"),
    ] {
        let dir = repo(name, &[("in/a.txt", b"a\n"), ("out/b.txt", b"b\n")]);
        git(&dir, &["sparse-checkout", "set", option, "in"]);
        assert!(!dir.join("out").exists());
        // The sparse index keeps only the name of the folder.
        let index = String::from_utf8(git(&dir, &["ls-files", "--sparse"])).unwrap();
        assert_eq!(index.contains("out/b.txt"), name == "sparse", "{index}");
        write(&dir, "in/a.txt", "x\n");
        add(name, &dir, &["unstaged M in/a.txt"]);
    }

    let dir = repo("nested", text);
    fs::create_dir(dir.join("inner")).unwrap();
    git(&dir.join("inner"), &["init", "-q"]);
    write(&dir, "inner/a.txt", "a\n");
    commit(&dir.join("inner"));
    write(&dir, "inner/new.txt", "n\n");
    add("nested", &dir, &["unstaged U inner/"]);

    let dir = repo(
        "replaced",
        &[
            ("a.txt", b"a\n"),
            ("folder/b.txt", b"b\n"),
            ("other/b.txt", b"b\n"),
            ("ignored/tracked.txt", b"t\n"),
            ("ignored/same.txt", b"s\n"),
            ("trusted.txt", b"t\n"),
        ],
    );
    write(&dir, ".git/info/exclude", "/ignored/\n");
    git(&dir, &["update-index", "--assume-unchanged", "trusted.txt"]);
    write(&dir, "trusted.txt", "changed\n");
    fs::remove_file(dir.join("a.txt")).unwrap();
    write(&dir, "a.txt/inside.txt", "i\n");
    // The same file is still there through the link, and for Git it is gone.
    fs::remove_dir_all(dir.join("folder")).unwrap();
    link("other", &dir.join("folder"), true);
    write(&dir, "ignored/tracked.txt", "changed\n");
    write(&dir, "ignored/new.txt", "n\n");
    fs::create_dir(dir.join("empty")).unwrap();
    let changes = [
        "unstaged D a.txt",
        "unstaged D folder/b.txt",
        "unstaged M ignored/tracked.txt",
        "unstaged U a.txt/inside.txt",
        "unstaged U folder",
    ];
    add("replaced", &dir, &changes);

    // The rules of one folder win over the ones above. The ones that are not on the disk come from the index.
    let dir = repo(
        "attributes",
        &[
            (".gitattributes", b"*.txt text eol=crlf\n"),
            ("a.txt", b"one\ntwo\n"),
            ("raw/.gitattributes", b"*.txt -text\n"),
            ("raw/a.txt", b"a\n"),
            ("gone/.gitattributes", b"*.txt -text\n"),
            ("gone/a.txt", b"a\n"),
        ],
    );
    checkout_crlf(&dir);
    write(&dir, "raw/a.txt", "a\r\n");
    write(&dir, "gone/a.txt", "a\r\n");
    fs::remove_file(dir.join("gone/.gitattributes")).unwrap();
    let changes = [
        "unstaged D gone/.gitattributes",
        "unstaged M gone/a.txt",
        "unstaged M raw/a.txt",
    ];
    add("attributes", &dir, &changes);

    // Files where the spaces changed, alone and with something else.
    let dir = repo(
        "spaces",
        &[
            ("only.txt", b"f(a, b)\n\tc \r\nend"),
            ("margin.txt", b"}\n}\n"),
            ("end.txt", b"a\nb\nc\n"),
            ("empty.txt", b"a\nb\n"),
            ("old.txt", long("a b").as_bytes()),
        ],
    );
    write(&dir, "only.txt", " f(a,b)\nc\nend\n");
    // Only how far each line is from the margin says which of them is the new one.
    write(&dir, "margin.txt", "}\n}\n    }\n");
    write(&dir, "end.txt", "a\n b");
    write(&dir, "empty.txt", "a\n\n \nb\n");
    git(&dir, &["mv", "old.txt", "new.txt"]);
    write(
        &dir,
        "new.txt",
        long("a b").replacen("a b", "a  b", 3) + "last\n",
    );
    git(&dir, &["add", "new.txt"]);
    let changes = [
        "staged R old.txt -> new.txt",
        "unstaged M empty.txt",
        "unstaged M end.txt",
        "unstaged M margin.txt",
        "unstaged M only.txt",
    ];
    add("spaces", &dir, &changes);

    let dir = repo(
        "not-text",
        &[("a.bin", b"\0\x01"), ("latin1.txt", b"\xE9\n")],
    );
    write(&dir, "a.bin", b"\0\x02\x03");
    write(&dir, "latin1.txt", b"\xE0\n");
    let changes = ["unstaged M a.bin", "unstaged M latin1.txt"];
    add("not-text", &dir, &changes);

    // Only one side of a merge renamed the file, before and after the other one changed it.
    let dir = repo(
        "renamed on one side",
        &[("dir/old.txt", long("line").as_bytes())],
    );
    let start = 2_000_000_000;
    let commit_at = |date: u32, args: &[&str]| {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@t"]);
        git.args(args).current_dir(&dir);
        git.env("GIT_COMMITTER_DATE", format!("{} +0000", start + date));
        let out = git.output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    };
    git(&dir, &["switch", "-q", "-c", "side"]);
    for (date, message) in [(10, "Side, before"), (30, "Side, after")] {
        write(&dir, "dir/old.txt", long("line") + message + "\n");
        commit_at(date, &["commit", "-q", "-a", "-m", message]);
    }
    git(&dir, &["switch", "-q", "main"]);
    git(&dir, &["mv", "dir/old.txt", "new.txt"]);
    commit_at(20, &["commit", "-q", "-m", "Rename"]);
    write(&dir, "other.txt", "o\n");
    git(&dir, &["add", "-A"]);
    commit_at(40, &["commit", "-q", "-m", "Another file"]);
    commit_at(50, &["merge", "-q", "--no-ff", "-m", "Join", "side"]);
    write(&dir, "new.txt", long("line") + "last\n");
    commit_at(60, &["commit", "-q", "-a", "-m", "Last"]);
    // It goes back inside, for who opens only that folder.
    git(&dir, &["mv", "new.txt", "dir/again.txt"]);
    commit_at(70, &["commit", "-q", "-m", "Inside"]);
    fs::copy(dir.join("dir/again.txt"), dir.join("dir/copy.txt")).unwrap();
    git(&dir, &["add", "-A"]);
    commit_at(80, &["commit", "-q", "-m", "Copy"]);
    add("renamed on one side", &dir, &[]);
    add("renamed outside", &dir.join("dir"), &[]);

    let dir = with_history(base, repo("history", text));
    add("history", &dir, &[]);
    add("history folder", &dir.join("dir"), &[]);
    let shallow = base.join("shallow");
    let clone = ["clone", "-q", "-c", "core.autocrlf=false", "--depth=2"];
    git(
        base,
        &[&clone[..], &[&self::address(&dir), "shallow"]].concat(),
    );
    assert!(shallow.join(".git/shallow").is_file());
    add("shallow", &shallow, &[]);
    all
}

/// Commits of every kind: merges, one without changes, dates out of order, and each type of change.
fn with_history(base: &Path, dir: PathBuf) -> PathBuf {
    let at = |date: u32, args: &[&str]| {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .env("GIT_COMMITTER_DATE", format!("{date} +0000"))
            .current_dir(&dir);
        let out = git.output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    let commit = |date: u32, message: &str| {
        git(&dir, &["add", "-A"]);
        let when = format!("{} -0330", date - 60);
        let args = ["commit", "-q", "--allow-empty", "--date", &when, "-m"];
        at(date, &[&args[..], &[message]].concat());
    };
    let start = 2_000_000_000;
    git(&dir, &["switch", "-q", "-c", "side"]);
    write(&dir, "dir/c.txt", "side\n");
    commit(start + 50, "Side\nin two lines\n\nThe body, with ção.");
    write(&dir, "dir/c.txt", "c\n");
    commit(start + 20, "Undo, with a date before its parent");
    git(&dir, &["switch", "-q", "main"]);
    write(&dir, "b.txt", "main\n");
    commit(start + 30, "Outside the folder");
    // The folder is the same on both sides, so only one of them counts there.
    at(
        start + 60,
        &["merge", "-q", "--no-ff", "-m", "Merge", "side"],
    );
    git(&dir, &["switch", "-q", "-c", "other"]);
    write(&dir, "dir/other.txt", "o\n");
    commit(start + 70, "Other");
    git(&dir, &["switch", "-q", "main"]);
    write(&dir, "dir/main.txt", "m\n");
    commit(start + 70, "Main, with the same date");
    // And here it is not the same as in any of them.
    at(
        start + 80,
        &["merge", "-q", "--no-ff", "-m", "Join", "other"],
    );
    commit(start + 90, "Nothing");
    // A folder takes the place of a file, and the other way.
    fs::remove_file(dir.join("a.txt")).unwrap();
    write(&dir, "a.txt/inside.txt", "i\n");
    fs::remove_file(dir.join("dir/c.txt")).unwrap();
    write(&dir, "dir/c.txt/deep/d.txt", "d\n");
    commit(start + 100, "Folder");
    fs::remove_dir_all(dir.join("a.txt")).unwrap();
    write(&dir, "a.txt", "back\n");
    git(&dir, &["add", "-A"]);
    git(&dir, &["update-index", "--chmod=+x", "b.txt"]);
    let link = base.join("history-link");
    fs::write(&link, "a.txt").unwrap();
    let hash = git(&dir, &["hash-object", "-w", link.to_str().unwrap()]);
    let hash = String::from_utf8(hash).unwrap();
    let entry = format!("120000,{},dir/main.txt", hash.trim());
    git(&dir, &["update-index", "--cacheinfo", &entry]);
    at(start + 110, &["commit", "-q", "-m", "Type and permission"]);
    // The folder on the disk still has the old ones.
    git(&dir, &["config", "core.symlinks", "false"]);
    git(&dir, &["reset", "-q", "--hard"]);

    // Branches to compare. Each one has the files of another commit.
    let branch = |name: &str, date: u32, files: &str, parents: &[&str]| {
        let files = format!("{files}^{{tree}}");
        let parents = parents.iter().flat_map(|parent| ["-p", parent]);
        let args = ["commit-tree", &files, "-m", name];
        let id = at(
            start + date,
            &Vec::from_iter(args.into_iter().chain(parents)),
        );
        git(&dir, &["branch", name, &id]);
    };
    branch("alone", 200, "main", &[]);
    // Two merges of the same commits, so two of them are the last ones in common.
    branch("left", 210, "other", &["other"]);
    branch("right", 220, "side", &["other"]);
    branch("left-merge", 230, "main", &["left", "right"]);
    branch("right-merge", 240, "side~1", &["right", "left"]);
    // Dates that go back.
    branch("early", 1, "other", &["left-merge"]);
    branch("after-early", 250, "side", &["early"]);
    branch("other-early", 2, "main~2", &["left-merge"]);
    // Merges with commits that the other branch also has. It is the newest: Git may decide whether a merge
    // changed a folder before it gets to the other branch, and then the answer depends on the dates.
    branch("with-main", 290, "main", &["side~1", "main"]);
    branch("with-older", 270, "main~1", &["side~1", "main~1"]);
    branch("with-both", 280, "side", &["with-older", "main~2"]);
    // A tag of a tag, with the name of a branch that is at another commit, and one that is not of a commit.
    git(&dir, &["tag", "-a", "-m", "One", "v1", "left-merge"]);
    git(&dir, &["tag", "-a", "-m", "Two", "side", "v1"]);
    git(&dir, &["tag", "a-file", "main:b.txt"]);
    dir
}

/// What `programs` configures. Each one leaves a file with its name when it runs.
pub const PROGRAMS: [&str; 8] = [
    "clean",
    "command",
    "fetch",
    "fsmonitor",
    "hook",
    "process",
    "smudge",
    "textconv",
];

/// A repository that asks Git to run a program for almost everything (docs/spec.md, section 5), and the
/// empty folder where they leave their traces. It needs the environment of `build`.
pub fn programs(base: &Path, name: &str) -> (Repo, PathBuf) {
    let (dir, traces) = (base.join(name), base.join(format!("{name}-traces")));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&traces).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "core.autocrlf", "false"]);
    let rules = "clean.txt filter=clean\nprocess.txt filter=process\n\
                 textconv.txt diff=textconv\ncommand.txt diff=command\n";
    write(&dir, ".gitattributes", rules);
    let files = ["clean", "command", "missing", "process", "textconv"].map(|n| format!("{n}.txt"));
    for file in &files {
        write(&dir, file, format!("{file}\n"));
    }
    commit(&dir);
    for file in &files {
        write(&dir, file, "changed\n");
    }
    // Git would ask the other repository for this one.
    let hash = String::from_utf8(git(&dir, &["rev-parse", "HEAD:missing.txt"])).unwrap();
    let (folder, file) = hash.trim().split_at(2);
    let object = dir.join(".git/objects").join(folder).join(file);
    // Git makes it read-only, and Windows does not delete such a file.
    fs::rename(object, base.join(format!("{name}-object"))).unwrap();

    // Only now, so that nothing above runs them.
    let run = |program: &str, then: &str| {
        let trace = traces.join(program);
        let trace = trace.to_str().unwrap().replace('\\', "/");
        format!("echo ran >> '{trace}'; {then}")
    };
    let source = dir.to_str().unwrap().replace('\\', "/");
    for (key, value) in [
        ("filter.clean.clean", run("clean", "cat")),
        ("filter.clean.smudge", run("smudge", "cat")),
        ("filter.process.process", run("process", "false")),
        ("diff.textconv.textconv", run("textconv", "cat")),
        ("diff.command.command", run("command", "true")),
        ("core.fsmonitor", run("fsmonitor", "false")),
        ("core.repositoryFormatVersion", "1".into()),
        ("extensions.partialClone", "origin".into()),
        ("remote.origin.promisor", "true".into()),
        ("remote.origin.url", source),
        ("remote.origin.uploadpack", run("fetch", "false")),
    ] {
        git(&dir, &["config", key, &value]);
    }
    let hook = dir.join(".git/hooks/post-index-change");
    let text = format!("#!/bin/sh\n{}\n", run("hook", "true"));
    write(&dir, ".git/hooks/post-index-change", text);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(hook.is_file());
    let changes = vec![
        "unstaged ? clean.txt",
        "unstaged ? process.txt",
        "unstaged M command.txt",
        "unstaged M missing.txt",
        "unstaged M textconv.txt",
    ];
    let repo = Repo {
        name: "programs",
        folder: dir,
        changes,
    };
    (repo, traces)
}

/// Uses the real Git in a repository like the one of the test. A trap that Git does not fall into would
/// prove nothing.
pub fn check_that_programs_run(base: &Path) {
    let (repo, traces) = programs(base, "programs-control");
    assert_eq!(ran(&traces), Vec::<String>::new());
    for args in [
        // The regular one, which also writes the index.
        &["status"][..],
        &["diff", "--", "clean.txt", "command.txt", "textconv.txt"],
        // Older versions of Git, such as 2.47, see the change in the size and do not filter it above.
        &["diff", "--", "process.txt"],
        &["cat-file", "--filters", "HEAD:clean.txt"],
        &["cat-file", "-p", "HEAD:missing.txt"],
        &["add", "textconv.txt"],
    ] {
        // Some fail, because the programs do nothing useful.
        let mut git = Command::new("git");
        git.args(args).current_dir(&repo.folder).output().unwrap();
    }
    assert_eq!(ran(&traces), PROGRAMS);
}

/// The programs that left a trace.
pub fn ran(traces: &Path) -> Vec<String> {
    let names = fs::read_dir(traces).unwrap();
    let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

/// The files of a commit, written like the ones of Git.
pub fn names(files: &[ChangedFile]) -> Vec<String> {
    let line = |file: &ChangedFile| {
        let kind = match file.kind {
            ChangeKind::Modified => "M",
            ChangeKind::Added => "A",
            ChangeKind::Deleted => "D",
            ChangeKind::Renamed => "R",
            ChangeKind::Type => "T",
            kind => panic!("{kind:?}"),
        };
        let from = file.from.as_ref().map(|from| format!("{from} -> "));
        format!("{kind} {}{}", from.unwrap_or_default(), file.path)
    };
    files.iter().map(line).collect()
}

/// The answer of `git diff --name-status -z`.
pub fn names_of_git(text: &str) -> Vec<String> {
    let mut parts = text.split_terminator('\0');
    let mut all = vec![];
    while let Some(kind) = parts.next() {
        let path = parts.next().unwrap();
        all.push(match kind.starts_with('R') {
            // How much is the same comes after the letter.
            true => format!("R {path} -> {}", parts.next().unwrap()),
            false => format!("{kind} {path}"),
        });
    }
    all
}

/// The reference command of the spec (G3). `-z` only keeps the names as they are.
pub fn reference(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.env("LC_ALL", "C")
        .current_dir(folder)
        .args(["--no-optional-locks", "status", "--porcelain=v2", "-z"])
        .args(["--find-renames", "--untracked-files=all"])
        .args(["--ignore-submodules=dirty", "--", "."]);
    git
}

/// What the reference command says, as `group type path`, with the path inside the open folder.
pub fn changes(folder: &Path) -> BTreeSet<String> {
    let out = reference(folder).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let prefix = String::from_utf8(git(folder, &["rev-parse", "--show-prefix"])).unwrap();
    let mut all = BTreeSet::new();
    let out = String::from_utf8(out.stdout).unwrap();
    let mut lines = out.split_terminator('\0');
    while let Some(line) = lines.next() {
        // With `-z`, the paths start at the root of the repository.
        let mut add = |group: &str, kind: &str, from: Option<&str>, path: &str| {
            let inside = |path: &str| path.strip_prefix(prefix.trim_end()).unwrap().to_string();
            let from = from.map(|from| inside(from) + " -> ").unwrap_or_default();
            assert!(all.insert(format!("{group} {kind} {from}{}", inside(path))));
        };
        match line.split_at(2) {
            ("? ", path) => add("unstaged", "U", None, path),
            ("u ", rest) => add("conflict", "C", None, rest.splitn(10, ' ').last().unwrap()),
            ("1 ", rest) => {
                let path = rest.splitn(8, ' ').last().unwrap();
                for (group, kind) in [("staged", &rest[..1]), ("unstaged", &rest[1..2])] {
                    if kind != "." {
                        add(group, kind, None, path);
                    }
                }
            }
            ("2 ", rest) => {
                let path = rest.splitn(9, ' ').last().unwrap();
                let from = lines.next().unwrap();
                for (group, kind) in [("staged", &rest[..1]), ("unstaged", &rest[1..2])] {
                    if kind != "." {
                        add(group, kind, (kind == "R").then_some(from), path);
                    }
                }
            }
            _ => panic!("{line}"),
        }
    }
    all
}
