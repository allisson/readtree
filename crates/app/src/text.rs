//! Every text of the interface, in one place, to translate later (docs/spec.md, S3).

use readtree_core::{Error, MAX_FILE_BYTES};

pub const APP: &str = "Readtree";
pub const NO_PROJECT: &str = "No open project";
pub const NO_PROJECT_HINT: &str = "Open a folder to read its code. Nothing in it is changed.";
pub const OPEN_PROJECT: &str = "Open project";
pub const NO_FILE: &str = "No open file";
pub const NO_FILE_HINT: &str = "Choose a file in the tree.";
pub const CANNOT_OPEN: &str = "Could not open";
pub const LARGE_FILE: &str = "Large file:";
pub const OPEN_ANYWAY: &str = "Open anyway";
pub const LAST_CONTENT: &str = "This is the last content read.";
pub const NOT_WATCHED: &str = "The system does not report every change here. The app updates when you come back to its window.";
pub const EMPTY_FOLDER: &str = "Empty folder";
pub const READ_ONLY: &str = "Read-only";
pub const GO_TO_FILE: &str = "Go to file";
pub const NO_FILE_FOUND: &str = "No file found";
pub const FILES: &str = "Files";
pub const LINK: &str = "link";
pub const LINK_OUTSIDE: &str = "link outside the project";
pub const LINK_BROKEN: &str = "broken link";

pub fn error(e: &Error) -> String {
    match e {
        Error::NotFound => "It does not exist.".into(),
        Error::NoPermission => "The system does not allow reading it.".into(),
        Error::Outside => "It points outside the project, so it is not followed.".into(),
        Error::LinkCycle => "Its symbolic links form a cycle.".into(),
        Error::NotAFolder => "It is not a folder.".into(),
        Error::NotAFile => "It is not a regular file.".into(),
        Error::Binary => "It is a binary file.".into(),
        Error::UnsupportedEncoding => {
            "Its encoding is not supported. UTF-8 works, and UTF-16 with a byte order mark.".into()
        }
        Error::Large(bytes) => {
            format!(
                "It has {} MB. It may take a while to open, and a lot of memory.",
                megabytes(bytes)
            )
        }
        Error::TooLarge(bytes) => {
            let limit = megabytes(&MAX_FILE_BYTES);
            format!(
                "It has {} MB, and the limit is {limit} MB.",
                megabytes(bytes)
            )
        }
        Error::Other(message) => message.clone(),
    }
}

/// Rounds up, so that a file just over a limit does not show the limit itself.
fn megabytes(bytes: &u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}
