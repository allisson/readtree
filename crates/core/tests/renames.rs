//! Moves, changes and deletes files by chance, and compares each commit with the real Git (docs/spec.md, G7).
//! One test in its own process, because it changes the environment.

#[allow(dead_code)]
mod common;
#[allow(dead_code)]
#[path = "common/repos.rs"]
mod repos;

use common::{TempDir, git};
use readtree_core::Core;
use std::collections::BTreeMap;
use std::fs;

/// Always the same numbers, so that a failure happens again.
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % end
    }

    /// Few different lines, so that many files are alike.
    fn line(&mut self) -> String {
        let end = ["\n", "\r\n", " and more of it\n"][self.below(3)];
        let long = [1, 1, 1, 90][self.below(4)];
        format!("{}{end}", "ab ".repeat(long) + &self.below(40).to_string())
    }
}

#[test]
fn the_renamed_files_are_the_ones_of_git() {
    let dir = TempDir::new("renames");
    let empty = dir.0.join("empty");
    fs::write(&empty, "").unwrap();
    // SAFETY: this is the only test of the process, and it has no other thread yet.
    unsafe {
        std::env::set_var("GIT_CONFIG_SYSTEM", &empty);
        std::env::set_var("GIT_CONFIG_GLOBAL", &empty);
    }
    let repo = dir.0.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);

    let mut chance = Chance(1);
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let name = |chance: &mut Chance| {
        let (folder, file) = (chance.below(6), chance.below(25));
        format!("d{folder}/{file}.txt")
    };
    for _ in 0..60 {
        for _ in 0..25 {
            let old = files.keys().nth(chance.below(files.len().max(1))).cloned();
            match (chance.below(6), old) {
                (0, Some(old)) => {
                    files.remove(&old);
                }
                (1..4, Some(old)) => {
                    let mut lines = files.remove(&old).unwrap();
                    for _ in 0..chance.below(8) {
                        match chance.below(lines.len() + 1) {
                            at if at < lines.len() && chance.below(2) == 0 => {
                                lines.remove(at);
                            }
                            at => lines.insert(at, chance.line()),
                        }
                    }
                    files.insert(name(&mut chance), lines);
                }
                (4, Some(old)) => {
                    let lines = files[&old].clone();
                    files.insert(name(&mut chance), lines);
                }
                _ => {
                    let count = chance.below(15);
                    let mut lines: Vec<_> = (0..count).map(|_| chance.line()).collect();
                    if chance.below(5) == 0 {
                        lines.insert(0, "\0".into());
                    }
                    if chance.below(5) == 0 {
                        lines.push("no end".into());
                    }
                    files.insert(name(&mut chance), lines);
                }
            }
        }
        for item in fs::read_dir(&repo).unwrap().map(|item| item.unwrap()) {
            if item.file_name() != ".git" {
                fs::remove_dir_all(item.path()).unwrap();
            }
        }
        for (name, lines) in &files {
            let file = repo.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, lines.concat()).unwrap();
        }
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "c"]);
    }

    let core = Core::default();
    let id = core.open_picked(&repo).unwrap();
    let mut history = core.history(id, None, None).unwrap().unwrap();
    let commits = core.commits(id, &mut history).unwrap();
    assert_eq!(commits.len(), 60);
    let mut count = 0;
    // Two commits, and then two that are further apart.
    for apart in [1, 7] {
        for pair in commits.windows(apart + 1) {
            let (to, from) = (pair[0].id, pair[apart].id);
            let ours = repos::names(&core.changed_files(id, from, to).unwrap());
            let (from, to) = (from.to_string(), to.to_string());
            let theirs = git(&repo, &["diff", "-M", "--name-status", "-z", &from, &to]);
            let theirs = repos::names_of_git(std::str::from_utf8(&theirs).unwrap());
            assert_eq!(ours, theirs, "{from}..{to}");
            count += ours.iter().filter(|line| line.starts_with("R ")).count();
        }
    }
    assert!(count > 500, "only {count} files had another name");
}
