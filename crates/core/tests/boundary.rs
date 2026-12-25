//! Only `settings.rs` writes to the disk (docs/spec.md, section 5). This reads the source of the core.

use std::fs;
use std::path::Path;

const WRITES: &[&str] = &[
    "fs::write",
    "File::create",
    "File::options",
    "OpenOptions",
    "create_dir",
    "remove_file",
    "remove_dir",
    "rename(",
    "fs::copy",
    "hard_link",
    "::symlink(",
    "symlink_file",
    "symlink_dir",
    "set_permissions",
    "set_modified",
    "set_len",
    "Command",
];

#[test]
fn only_the_settings_are_written() {
    let mut files = 0;
    for item in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
        let path = item.unwrap().path();
        assert!(path.is_file(), "look in {} too", path.display());
        let source = fs::read_to_string(&path).unwrap();
        // The tests of each file are at its end, and they write their own files.
        let code = source.split("#[cfg(test)]").next().unwrap();
        let found: Vec<_> = WRITES.iter().filter(|w| code.contains(**w)).collect();
        if path.ends_with("settings.rs") {
            assert!(!found.is_empty(), "the words of this test find nothing");
        } else {
            assert!(found.is_empty(), "{} uses {found:?}", path.display());
        }
        files += 1;
    }
    assert!(files > 5);
}
