//! Compares the branch of a reftable repository with the real Git (docs/spec.md, G2).

#[allow(dead_code)]
mod common;

use common::{TempDir, git};
use readtree_core::{Core, Error, Head};
use std::fs;
use std::path::Path;

fn head(folder: &Path) -> Result<Option<Head>, Error> {
    let core = Core::default();
    core.head(core.open_picked(folder).unwrap())
}

/// The commit is right only if nothing changed since it.
fn check(folder: &Path, expected: Head) {
    let core = Core::default();
    let id = core.open_picked(folder).unwrap();
    assert_eq!(core.head(id), Ok(Some(expected.clone())));
    let changes = core.status(id).unwrap().unwrap().changes;
    assert_eq!(changes, [], "{expected:?}");
}

fn text(folder: &Path, args: &[&str]) -> String {
    let out = String::from_utf8(git(folder, args)).unwrap();
    out.trim().to_string()
}

fn branch(name: &str) -> Head {
    Head::Branch(name.into())
}

fn commit(folder: &Path, content: &str) {
    fs::write(folder.join("a.txt"), content).unwrap();
    git(folder, &["add", "a.txt"]);
    git(folder, &["commit", "-q", "-m", "c"]);
}

fn tables(folder: &Path) -> Vec<String> {
    let list = fs::read_to_string(folder.join(".git/reftable/tables.list")).unwrap();
    list.lines().map(String::from).collect()
}

#[test]
fn finds_the_same_branch_as_git() {
    // With small blocks, the references fill many of them.
    for (hash, block) in [("sha1", "4096"), ("sha256", "4096"), ("sha1", "256")] {
        let base = TempDir::new(&format!("reftable-{hash}-{block}"));
        let (dir, tree) = (base.0.join("repo"), base.0.join("tree"));
        fs::create_dir(&dir).unwrap();
        let hash = format!("--object-format={hash}");
        git(
            &dir,
            &["init", "-q", "-b", "main", "--ref-format=reftable", &hash],
        );
        git(&dir, &["config", "reftable.blockSize", block]);
        // One table for each change, until `pack-refs`.
        git(&dir, &["config", "reftable.geometricFactor", "0"]);
        assert_eq!(head(&dir), Ok(Some(Head::NoCommits("main".into()))));

        commit(&dir, "main\n");
        check(&dir, branch("main"));
        let id = text(&dir, &["rev-parse", "HEAD"]);
        let refs: Vec<_> = (0..600)
            .map(|n| format!("create refs/heads/some/branch-{n} {id}\n"))
            .collect();
        let file = base.0.join("refs");
        fs::write(&file, refs.concat()).unwrap();
        let input = fs::File::open(&file).unwrap();
        let mut update = std::process::Command::new("git");
        let update = update.args(["update-ref", "--stdin"]).current_dir(&dir);
        assert!(update.stdin(input).status().unwrap().success());

        for name in ["some/branch-0", "some/branch-599", "some/branch-300", "z"] {
            git(&dir, &["switch", "-q", "-C", name]);
            commit(&dir, name);
            check(&dir, branch(name));
        }
        // An annotated tag has two hashes.
        git(&dir, &["tag", "-a", "-m", "t", "a-tag"]);
        check(&dir, branch("z"));
        git(
            &dir,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "other",
                tree.to_str().unwrap(),
            ],
        );
        check(&tree, branch("other"));
        check(&dir, branch("z"));

        git(&dir, &["switch", "-q", "--detach"]);
        let short = |dir: &Path| Head::Detached(text(dir, &["rev-parse", "HEAD"])[..7].into());
        check(&dir, short(&dir));
        git(&dir, &["symbolic-ref", "HEAD", "refs/heads/some/branch-7"]);
        assert_eq!(head(&dir), Ok(Some(branch("some/branch-7"))));
        git(&dir, &["update-ref", "-d", "refs/heads/some/branch-7"]);
        assert_eq!(
            head(&dir),
            Ok(Some(Head::NoCommits("some/branch-7".into())))
        );

        assert!(tables(&dir).len() > 1);
        git(&dir, &["switch", "-q", "-f", "some/branch-300"]);
        git(&dir, &["pack-refs"]);
        assert_eq!(tables(&dir).len(), 1);
        check(&dir, branch("some/branch-300"));
    }
}

#[test]
fn tables_that_are_not_valid_are_refused() {
    let base = TempDir::new("reftable-bad");
    let dir = base.0.join("repo");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main", "--ref-format=reftable"]);
    commit(&dir, "a\n");
    git(&dir, &["pack-refs"]);
    let name = tables(&dir).remove(0);
    let list = dir.join(".git/reftable/tables.list");
    let table = dir.join(".git/reftable").join(&name);
    let good = fs::read(&table).unwrap();

    // Outside the folder, a valid table is still refused.
    fs::write(base.0.join("0.ref"), &good).unwrap();
    let far = base.0.join("0.ref").to_str().unwrap().to_string();
    let many = format!("{name}\n").repeat(1001);
    for names in [
        "../../../0.ref",
        &far,
        "//192.0.2.1/share/0.ref",
        "0x1.ref",
        "0:a.ref",
        &many,
    ] {
        fs::write(&list, names).unwrap();
        assert!(head(&dir).is_err(), "{names}");
    }
    fs::write(&list, format!("{name}\n")).unwrap();
    assert_eq!(head(&dir), Ok(Some(branch("main"))));

    // The system may keep the file of the table read-only.
    fs::remove_file(&table).unwrap();
    // The references are in the first bytes.
    let end = good.len().min(140);
    for len in 0..end {
        fs::write(&table, &good[..len]).unwrap();
        // The branch is found before the end, or there is an error. There is never another answer.
        let found = head(&dir);
        assert!(
            found.is_err() || found == Ok(Some(branch("main"))),
            "{len}: {found:?}"
        );
    }
    for at in 0..end {
        for value in [0, 1, 0x7f, 0x80, 0xff] {
            let mut bad = good.clone();
            bad[at] = value;
            fs::write(&table, bad).unwrap();
            // Any answer, without a crash or a wait.
            let _ = head(&dir);
        }
    }

    fs::write(&table, &good).unwrap();
    git(
        &dir,
        &["config", "extensions.refStorage", "reftable:///far"],
    );
    assert_eq!(head(&dir), Err(Error::UnsupportedRepository));
    let core = Core::default();
    let id = core.open_picked(&dir).unwrap();
    assert_eq!(core.status(id).err(), Some(Error::UnsupportedRepository));
}
