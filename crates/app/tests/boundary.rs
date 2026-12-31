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
/// The only uses, each one exactly once. `picker.rs` gets the folder that the person chose, and hands it to
/// the core. `outside.rs` opens a link that the person followed, after the core checks it.
const ALLOWED: &[(&str, &[&str])] = &[
    ("src/picker.rs", &["prompt_for_paths", "open_picked"]),
    ("src/outside.rs", &["open_url"]),
];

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
            let allowed = ALLOWED.iter().find(|(file, _)| path.ends_with(file));
            let allowed = allowed.map_or(&[][..], |(_, words)| words);
            assert_eq!(found(&source), allowed, "{}", path.display());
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

/// Functions of the interface that show a text, or give it to a screen reader.
const SHOWS_TEXT: &[&str] = &[
    "label",
    "aria_label",
    "tooltip",
    "tooltip_with_action",
    "placeholder",
    "child",
    "message",
    "title",
];

/// The calls that show a text written right there, or joined there from pieces that contain words.
fn loose_texts(source: &str) -> Vec<&str> {
    let mut loose = vec![];
    for name in SHOWS_TEXT {
        for (at, _) in source.match_indices(&format!("{name}(")) {
            let argument = source[at + name.len() + 1..].trim_start();
            let argument = argument.strip_prefix("format!(").unwrap_or(argument);
            let Some(text) = argument.trim_start().strip_prefix('"') else {
                continue;
            };
            let text = text.split('"').next().unwrap();
            // What is between braces is a value, not a word.
            let words = text.split('{').map(|p| p.rsplit('}').next().unwrap());
            if words.flat_map(str::chars).any(char::is_alphabetic) {
                loose.push(text);
            }
        }
    }
    loose
}

/// So that a translation has one file to change (docs/spec.md, S3).
#[test]
fn every_text_is_in_one_file() {
    assert_eq!(loose_texts(r#"x.label("Open").child(y)"#), ["Open"]);
    assert_eq!(
        loose_texts("message(\n  format!(\"No {name}\"), y)"),
        ["No {name}"]
    );
    assert!(loose_texts(r#"x.child(format!("{a}:{b}")).label(text::open())"#).is_empty());
    for item in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
        let path = item.unwrap().path();
        let loose = fs::read_to_string(&path).unwrap();
        let loose = loose_texts(&loose);
        assert!(loose.is_empty(), "{} shows {loose:?}", path.display());
    }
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
    // `tree-sitter` only reads the text that it gets, and GPUI Kit already brings it.
    let known = [
        "readtree-core",
        "gpui",
        "gpui-kit",
        "tree-sitter",
        "sys-locale",
    ];
    assert_eq!(names, known);
}
