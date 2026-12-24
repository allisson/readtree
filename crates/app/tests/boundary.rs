//! The interface never touches the disk, the network or other programs: only the core does
//! (docs/spec.md, section 5). Both run in the same process, so this reads the source of the interface.

use std::fs;
use std::path::Path;

/// Words that give access to one of those. A path type is here because its methods read the disk
/// (`exists`, `read_dir`) and because GPUI loads an image from a path by itself.
const FORBIDDEN: &[&str] = &[
    "fs",
    "process",
    "net",
    "os",
    "Path",
    "PathBuf",
    "unsafe",
    "include",
    "http_client",
    "set_http_client",
    "open_url",
    "open_with_system",
    "reveal_path",
    "prompt_for_paths",
    "prompt_for_new_path",
    "open_picked",
];
/// `picker.rs` gets the folder that the person chose, and hands it to the core.
const IN_PICKER: &[&str] = &["prompt_for_paths", "open_picked"];

/// The forbidden words in the code. Comments and texts count too: rename them.
fn found(source: &str) -> Vec<&str> {
    let words = source.split(|c: char| !c.is_alphanumeric() && c != '_');
    words.filter(|w| FORBIDDEN.contains(w)).collect()
}

#[test]
fn the_interface_uses_only_the_core() {
    let mut files = 0;
    let mut todo = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(dir) = todo.pop() {
        for item in fs::read_dir(dir).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                todo.push(path);
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            let mut words = found(&source);
            if path.ends_with("src/picker.rs") {
                assert_eq!(words, IN_PICKER, "each one exactly once in picker.rs");
                words.clear();
            }
            assert!(words.is_empty(), "{} uses {words:?}", path.display());
            files += 1;
        }
    }
    assert!(files > 3);
}

#[test]
fn finds_every_way_of_writing_it() {
    for bad in [
        "std::fs::read(x)",
        "use std::{fs as f, io};",
        "use std::{\n    net::TcpStream,\n};",
        "use std as s; s::process::exit(1)",
        "let p: PathBuf = x;",
    ] {
        assert!(!found(bad).is_empty(), "{bad}");
    }
    assert!(found("let offset = network + self.fsx;").is_empty());
}

/// Any other crate could read the disk for the interface, so a new one is a decision to review here.
#[test]
fn the_interface_has_no_other_dependency() {
    let manifest = include_str!("../Cargo.toml");
    let section = manifest.split("\n[dependencies]\n").nth(1).unwrap();
    let section = section.split("\n[").next().unwrap();
    let names: Vec<_> = section
        .lines()
        .filter(|l| l.starts_with(|c: char| c.is_alphabetic()))
        .map(|l| l.split(' ').next().unwrap())
        .collect();
    assert_eq!(names, ["readtree-core", "gpui", "gpui-kit"]);
}
