//! Compares the current branch with what the real Git says (docs/spec.md, G1 and G2).

#[allow(dead_code)]
mod common;

use common::{TempDir, git, snapshot};
use readtree_core::{Core, Error, Head, Status};
use std::fs;
use std::path::Path;

fn head(folder: &Path) -> Result<Option<Head>, Error> {
    let core = Core::default();
    let id = core.open_picked(folder).unwrap();
    core.head(id)
}

fn status(folder: &Path) -> Result<Option<Status>, Error> {
    let core = Core::default();
    core.status(core.open_picked(folder).unwrap())
}

fn branch(name: &str) -> Result<Option<Head>, Error> {
    Ok(Some(Head::Branch(name.into())))
}

fn detached(folder: &Path) -> Result<Option<Head>, Error> {
    let hash = String::from_utf8(git(folder, &["rev-parse", "HEAD"])).unwrap();
    Ok(Some(Head::Detached(hash[..7].into())))
}

#[test]
fn shows_where_the_repository_is() {
    let base = TempDir::new("branch");
    assert_eq!(head(&base.0), Ok(None));

    for format in ["sha1", "sha256"] {
        let repo = base.0.join(format);
        let sub = repo.join("a/b");
        fs::create_dir_all(&sub).unwrap();
        let format = format!("--object-format={format}");
        git(&repo, &["init", "-q", "-b", "main", &format]);
        assert_eq!(head(&repo), Ok(Some(Head::NoCommits("main".into()))));
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "first"]);
        assert_eq!(head(&repo), branch("main"));
        assert_eq!(head(&sub), branch("main"));

        git(&repo, &["switch", "-q", "-c", "feature/ação"]);
        assert_eq!(head(&repo), branch("feature/ação"));
        // The branch leaves its own file and goes to the list.
        git(&repo, &["pack-refs", "--all"]);
        assert_eq!(head(&repo), branch("feature/ação"));
        // The branch `feature/ação` also means a folder with the name of this one. In the list, the name
        // of this one is only the start of another.
        fs::create_dir_all(repo.join(".git/refs/heads/feature")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feature\n").unwrap();
        assert_eq!(head(&repo), Ok(Some(Head::NoCommits("feature".into()))));
        git(&repo, &["symbolic-ref", "HEAD", "refs/heads/main"]);

        // A worktree has its own branch, and `.git` is a file.
        let tree = repo.with_extension("tree");
        let path = tree.to_str().unwrap();
        git(&repo, &["worktree", "add", "-q", "-b", "other", path]);
        fs::create_dir(tree.join("c")).unwrap();
        assert_eq!(head(&tree), branch("other"));
        assert_eq!(head(&tree.join("c")), branch("other"));
        assert_eq!(head(&repo), branch("main"));

        git(&tree, &["switch", "-q", "--detach"]);
        assert_eq!(head(&tree), detached(&tree));
        git(&tree, &["switch", "-q", "--orphan", "empty"]);
        assert_eq!(head(&tree), Ok(Some(Head::NoCommits("empty".into()))));
        git(&repo, &["switch", "-q", "--detach"]);
        let before = snapshot(&base.0);
        assert_eq!(head(&sub), detached(&repo));
        assert_eq!(before, snapshot(&base.0), "reading changed something");
    }
}

/// None of these is read, and none may wait for the other computer or for a pipe.
#[test]
fn hostile_repositories_have_no_branch() {
    let base = TempDir::new("branch-traps");
    let project = common::build(&base.0);
    for name in ["git-file", "git-common", "git-link", "git-head"] {
        let folder = project.join("src/traps").join(name);
        assert_eq!(head(&folder), Err(Error::Outside), "{name}");
        assert_eq!(status(&folder), Err(Error::Outside), "{name}");
    }
    for name in [
        "git-config",
        "git-borrowed",
        "git-objects",
        "git-pack",
        "git-object",
    ] {
        let folder = project.join("src/traps").join(name);
        assert_eq!(status(&folder), Err(Error::Outside), "{name}");
    }
    let core = Core::default();
    let branches = |name: &str| {
        let folder = project.join("src/traps").join(name);
        core.branches(core.open_picked(&folder).unwrap())
    };
    assert_eq!(branches("git-refs"), Err(Error::Outside));
    assert_eq!(branches("git-branch"), Ok(vec![]));
    #[cfg(unix)]
    assert_eq!(
        status(&project.join("src/traps/git-pipe")),
        Err(Error::NotAFile)
    );
    // For the project, each one is a repository inside it, and is not opened to list the changes.
    let changes = status(&project).unwrap().unwrap().changes;
    let is_there = |name: &str| changes.iter().any(|c| c.is_folder && c.path.name() == name);
    assert!(
        is_there("git-file") && is_there("git-objects"),
        "{changes:?}"
    );
}
