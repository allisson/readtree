//! Only `settings.rs` writes to the disk, and only `remote.rs` uses the network (docs/spec.md, section 5).
//! This reads the source of the core.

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

const NETWORK: &[&str] = &[
    "ureq",
    "net::",
    "::net",
    "TcpStream",
    "UdpSocket",
    "ToSocketAddrs",
];

#[test]
fn only_one_file_writes_and_only_one_uses_the_network() {
    let mut files = 0;
    for item in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap() {
        let path = item.unwrap().path();
        assert!(path.is_file(), "look in {} too", path.display());
        let source = fs::read_to_string(&path).unwrap();
        // The tests of each file are at its end, and they write their own files.
        let code = source.split("#[cfg(test)]").next().unwrap();
        for (words, allowed) in [(WRITES, "settings.rs"), (NETWORK, "remote.rs")] {
            let found: Vec<_> = words.iter().filter(|w| code.contains(**w)).collect();
            if path.ends_with(allowed) {
                assert!(!found.is_empty(), "the words of this test find nothing");
            } else {
                assert!(found.is_empty(), "{} uses {found:?}", path.display());
            }
        }
        files += 1;
    }
    assert!(files > 5);
}
