//! Checks with the real Git that each test repository has the case it was made for.
//! One test in its own process, because it changes the environment.

#[allow(dead_code)]
mod common;
#[path = "common/repos.rs"]
mod repos;

use common::{TempDir, snapshot};
use readtree_core::{Core, Head, RelPath};

#[test]
fn each_repository_has_its_case() {
    let base = TempDir::new("repos");
    let all = repos::build(&base.0);
    let before = snapshot(&base.0);
    for repo in &all {
        let expected = repo.changes.iter().map(|c| c.to_string()).collect();
        assert_eq!(repos::changes(&repo.folder), expected, "{}", repo.name);

        // The files can be read in all of them, and the branch in all that the core supports.
        let core = Core::default();
        let id = core.open_picked(&repo.folder).unwrap();
        assert!(!core.list(id, &RelPath::root()).unwrap().is_empty());
        let head = core.head(id);
        match repo.name {
            "reftable" | "sha256-reftable" => assert!(head.is_err()),
            "no-commits" => assert_eq!(head, Ok(Some(Head::NoCommits("main".into())))),
            "worktree" => assert_eq!(head, Ok(Some(Head::Branch("other".into())))),
            name => assert_eq!(head, Ok(Some(Head::Branch("main".into()))), "{name}"),
        }
    }
    assert_eq!(before, snapshot(&base.0), "reading changed something");

    // Only an administrator can give a file to another person, so Git is told that the owner is another.
    // shortcut: the core never sees such a repository, until a system of the tests can make one.
    let mut other_owner = repos::reference(&all[0].folder);
    let out = other_owner.env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1");
    let out = out.output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(error.contains("dubious ownership"), "{error}");
}
