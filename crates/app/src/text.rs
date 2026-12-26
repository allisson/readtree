//! Every text of the interface, in one place, to translate later (docs/spec.md, S3).

use readtree_core::{ChangeKind, Error, Group, Head, MAX_FILE_BYTES, NotText, Progress, Status};

pub const APP: &str = "Readtree";
pub const QUIT: &str = "Quit Readtree";
pub const NO_PROJECT: &str = "No open project";
pub const NO_PROJECT_HINT: &str = "Open a folder to read its code. Nothing in it is changed.";
pub const OPEN_PROJECT: &str = "Open project";
pub const CLOSE_PROJECT: &str = "Close project";
pub const RECENT: &str = "Recent";
pub const FIND_RECENT: &str = "Find a recent project";
pub const NO_RECENT_FOUND: &str = "No recent project found";
pub const CHOOSE_FOLDER: &str = "Choose a folder…";
pub const FOLDER_NOT_FOUND: &str = "Folder not found";
pub const TRY_AGAIN: &str = "Try again";
pub const REMOVE_PROJECT: &str = "Remove from sidebar";
pub const NO_FILE: &str = "No open file";
pub const NO_FILE_HINT: &str = "Choose a file in the tree.";
pub const OPEN_ANYWAY: &str = "Open anyway";
pub const SHOW_DIFF: &str = "Show diff";
pub const LAST_CONTENT: &str = "This is the last content read.";
pub const NOT_WATCHED: &str = "The system does not report every change here. The app updates when you come back to its window.";
pub const EMPTY_FOLDER: &str = "Empty folder";
pub const READ_ONLY: &str = "Read-only";
pub const GO_TO_FILE: &str = "Go to file";
pub const NO_FILE_FOUND: &str = "No file found";
pub const FILES: &str = "Files";
pub const CHANGES: &str = "Changes";
pub const SEARCH: &str = "Search";
pub const SEARCH_TERM: &str = "Search the project";
pub const MATCH_CASE: &str = "Match case";
pub const MATCH_CASE_LABEL: &str = "Aa";
pub const TOGGLE_SIDE: &str = "Show or hide side panel";
pub const DIVIDER: &str = "Width of the side panel";
pub const SMALLER_TEXT: &str = "Decrease text size";
pub const SMALLER_TEXT_LABEL: &str = "A−";
pub const LARGER_TEXT: &str = "Increase text size";
pub const LARGER_TEXT_LABEL: &str = "A+";
pub const USE_LIGHT: &str = "Use light theme";
pub const USE_DARK: &str = "Use dark theme";
pub const USE_SYSTEM: &str = "Use system theme";
pub const NOT_SAVED: &str = "The settings and the open projects could not be saved.";
pub const SETTINGS: &str = "Settings";
pub const CLOSE_SETTINGS: &str = "Close settings";
pub const RESTORE_DEFAULTS: &str = "Restore defaults";
pub const GENERAL: &str = "General";
pub const WHEN_OPENED: &str = "When the app opens";
pub const WHEN_OPENED_HINT: &str =
    "Starting empty, the projects of the last time are in the recent ones, without their tabs.";
pub const RESUME: &str = "Resume where I left off";
pub const START_EMPTY: &str = "Start empty";
pub const VERSION: &str = "Version";
pub const VERSION_HINT: &str = "Readtree does not check for updates.";
pub const APPEARANCE: &str = "Appearance";
pub const THEME: &str = "Theme";
pub const SYSTEM: &str = "System";
pub const LIGHT: &str = "Light";
pub const DARK: &str = "Dark";
pub const CODE_FONT: &str = "Code font";
pub const DOCUMENT_FONT: &str = "Document font";
pub const TEXT_SIZE: &str = "Text size";
pub const LINE_HEIGHT: &str = "Line height";
pub const COMPACT: &str = "Compact";
pub const NORMAL: &str = "Normal";
pub const RELAXED: &str = "Relaxed";
pub const LIGATURES: &str = "Ligatures";
pub const LIGATURES_HINT: &str = "Joins signs such as != and >= in the fonts that support it.";
pub const PREVIEW: &str = "Preview";
pub const PREVIEW_CODE: [&str; 4] = [
    "fn next(step: usize, last: usize) -> usize {",
    "    // 0O 1lI",
    "    if step >= last && last != 0 { last } else { step + 1 }",
    "}",
];
pub const PREVIEW_DOCUMENT: &str =
    "The README of a project says what it does, how to install it and where to read more.";
pub const READING: &str = "Reading";
pub const WRAP_LINES: &str = "Wrap long lines";
pub const WRAP_LINES_HINT: &str = "Avoids scrolling sideways.";
pub const NOT_WRAPPED: &str =
    "Wrapping is off in this file. It has a very long line, which also shows without colors.";
pub const CONFLICT: &str = "In conflict. The marked lines separate the versions. Resolve it in another program, because Readtree only reads files.";
/// Such as when one side deleted the file, or after someone resolved it without telling Git.
pub const CONFLICT_WITHOUT_LINES: &str = "In conflict, but nothing in the file separates the versions. Resolve it in another program, because Readtree only reads files.";
pub const DIFF_IN_CONFLICT_HINT: &str =
    "Git keeps more than one version of it now. View the file to see them.";
pub fn diff_in_conflict(name: &str) -> String {
    format!("{name} is in conflict")
}
pub const UNIFIED: &str = "Unified";
pub const SIDE_BY_SIDE: &str = "Side by side";
pub const VIEW_FILE: &str = "View file";
pub const VIEW_CHANGES: &str = "View changes";
pub const NO_CHANGED_LINES: &str = "No changed lines";
pub const NO_CHANGED_LINES_HINT: &str = "Both versions have the same text.";
pub const LINE_NUMBERS: &str = "Line numbers";
pub const SOURCE: &str = "Source";
/// The size is `MAX_BYTES` in `document.rs`.
pub const ONLY_SOURCE: &str =
    "This document has more than 1 MB or is too complex, so only its source shows.";
pub const TAB_WIDTH: &str = "Tab width";
pub const TAB_WIDTH_HINT: &str = "In spaces.";
pub const OPEN_MARKDOWN: &str = "Open Markdown in";
pub const OPEN_MARKDOWN_HINT: &str =
    "A tab where you chose Reading or Source stays with that choice.";
pub const DIFF: &str = "Diff";
pub const DIFF_FORMAT: &str = "Format";
pub const DIFF_FORMAT_HINT: &str = "A tab where you chose the format stays with that choice.";
pub const DIFF_LINES: &str = "Lines around each change";
/// The numbers are `MAX_WHOLE_BYTES` and `CONTEXT` in `diff.rs` of the core.
pub const DIFF_LINES_HINT: &str =
    "At most 10 when the two versions of the file have more than 5 MB together.";
pub const WHOLE_FILE: &str = "Whole file";
pub const SHORTCUTS: &str = "Shortcuts";
pub const FIND_IN_FILE: &str = "Find in file";
pub const SEARCH_PROJECT: &str = "Search in project";
pub const GO_TO_PROJECT: &str = "Go to project";
/// Between the first shortcut and the last one.
pub const TO: &str = "to";
pub const NEXT_TAB: &str = "Next tab";
pub const PREVIOUS_TAB: &str = "Previous tab";
pub const NEXT_CHANGE: &str = "Next change in the diff";
pub const PREVIOUS_CHANGE: &str = "Previous change in the diff";
pub const CLOSE_TAB: &str = "Close tab";
pub const LOAD_IMAGES: &str = "Load images";
pub const LINK: &str = "link";
pub const LINK_OUTSIDE: &str = "link outside the project";
pub const LINK_BROKEN: &str = "broken link";

/// `None` is the project itself.
pub fn cannot_open(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Could not open {name}"),
        None => "Could not open the project".into(),
    }
}

/// Of the repository of the project, in the footer.
pub fn head(head: &Result<Head, Error>) -> String {
    match head {
        Ok(Head::Branch(name)) => name.clone(),
        Ok(Head::NoCommits(name)) => format!("{name}, no commits yet"),
        Ok(Head::Detached(hash)) => format!("Detached at {hash}"),
        Err(_) => "The Git branch could not be read".into(),
    }
}

/// What the Changes panel says besides the list.
pub fn changes(read: &Result<Option<Status>, Error>) -> Option<&'static str> {
    match read {
        Ok(None) => {
            Some("This folder is not a Git repository. You can still read its files as usual.")
        }
        Ok(Some(status)) => match (status.is_part, status.changes.is_empty()) {
            (false, false) => None,
            (false, true) => Some("No changes since the last commit."),
            (true, false) => {
                Some("This folder is part of a larger repository. Only the changes in it show.")
            }
            (true, true) => {
                Some("No changes in this folder, which is part of a larger repository.")
            }
        },
        Err(Error::UnsupportedRepository) => Some(
            "The format of this Git repository is not supported yet. You can still read its files as usual.",
        ),
        Err(Error::MissingObject) => Some(
            "Part of the Git data is not on this computer, and Readtree never downloads it. You can still read the files as usual.",
        ),
        Err(_) => {
            Some("The Git repository could not be read. You can still read its files as usual.")
        }
    }
}

pub fn group(group: Group) -> &'static str {
    match group {
        Group::Conflict => "In conflict",
        Group::Unstaged => "Unstaged",
        Group::Staged => "Staged",
    }
}

/// The letter that Git uses, and what it means.
pub fn change(kind: ChangeKind) -> (&'static str, &'static str) {
    match kind {
        ChangeKind::Modified => ("M", "Modified"),
        ChangeKind::Added => ("A", "Added"),
        ChangeKind::Deleted => ("D", "Deleted"),
        ChangeKind::Type => ("T", "Type changed"),
        ChangeKind::Untracked => ("U", "Untracked"),
        ChangeKind::Conflict => ("C", "In conflict"),
        ChangeKind::NotCompared => ("Could not compare", "Could not compare"),
    }
}

/// The name of a project in the sidebar when its folder did not open.
pub fn unavailable(name: &str) -> String {
    format!("{name}, unavailable")
}

/// The name of a project in the sidebar when it has changes.
pub fn with_changes(name: &str, count: usize) -> String {
    match count {
        1 => format!("{name}, 1 changed file"),
        _ => format!("{name}, {count} changed files"),
    }
}

/// `again` when it is not there for the second time.
pub fn folder_was_at(name: &str, folder: &str, again: bool) -> String {
    let start = match again {
        true => format!("The folder is still not at {folder}."),
        false => format!("The {name} project was at {folder}."),
    };
    format!("{start} If it is on an external drive, connect it and try again.")
}

pub fn text_size_hint(min: u8, max: u8) -> String {
    format!("Of the code and the documents, from {min} to {max} pixels.")
}

/// About the font that the person typed.
pub fn typed_font(name: &str, found: bool) -> String {
    match (name, found) {
        ("", _) => {
            "Type the name of an installed font. Leave it empty to use the one of the system."
                .into()
        }
        (_, true) => format!("Using {name}."),
        (_, false) => {
            format!("{name} was not found on this computer. Using the font of the system.")
        }
    }
}

/// Of a link, which comes from the document and may be of any size.
pub fn address(address: &str) -> String {
    const MAX: usize = 300;
    match address.char_indices().nth(MAX) {
        Some((end, _)) => format!("{}…", &address[..end]),
        None => address.into(),
    }
}

pub fn not_opened(link: &str) -> String {
    format!("This link does not open: {}", address(link))
}

/// The sites are the ones found so far, so the text does not say that they are all.
pub fn blocked_images(sites: &[impl AsRef<str>]) -> String {
    let some: Vec<_> = sites.iter().take(3).map(|s| address(s.as_ref())).collect();
    format!(
        "This document has images from other sites, such as {}. Whoever hosts them will see your IP address.",
        some.join(", ")
    )
}

pub fn close_file(name: &str) -> String {
    format!("Close {name}")
}

/// Tells apart two open files with the same name.
pub fn file_in(name: &str, folder: &str) -> String {
    format!("{name} ({folder})")
}

/// The name of a tab with the changes of a file.
pub fn changes_of(name: &str, group: Group) -> String {
    match group {
        Group::Staged => format!("{name} (staged)"),
        _ => format!("{name} (changes)"),
    }
}

pub fn changed_lines(added: usize, removed: usize) -> String {
    let lines = if added == 1 { "line" } else { "lines" };
    let (added, removed) = (thousands(added as u64), thousands(removed as u64));
    format!("{added} {lines} added, {removed} removed")
}

/// The modes are the ones of Git.
pub fn mode_changed(old: u32, new: u32) -> String {
    let mode = |mode: u32| {
        let name = match mode {
            0o100644 => "file",
            0o100755 => "executable file",
            0o120000 => "symbolic link",
            0o160000 => "submodule",
            _ => return format!("{mode:o}"),
        };
        format!("{mode:o} ({name})")
    };
    format!("Mode changed from {} to {}.", mode(old), mode(new))
}

pub fn large_file(name: &str) -> String {
    format!("Large file: {name}")
}

pub fn large_diff(name: &str) -> String {
    format!("Large diff: {name}")
}

pub fn not_text_title(name: &str) -> String {
    format!("Cannot show the changes of {name} as text")
}

pub fn not_text(n: &NotText) -> String {
    let why = match n.why {
        Error::Binary => "It is a binary file, or was one.",
        _ => {
            "The encoding of a version is not supported. UTF-8 works, and UTF-16 with a byte order mark."
        }
    };
    let sizes = match (n.old_size, n.new_size) {
        (Some(old), Some(new)) => format!("Old size: {}. New size: {}.", bytes(old), bytes(new)),
        (Some(old), None) => format!("Old size: {}. The file was deleted.", bytes(old)),
        (None, Some(new)) => format!("The file is new. Size: {}.", bytes(new)),
        (None, None) => String::new(),
    };
    format!("{why} {sizes}")
}

/// Exact, because the two sizes may differ by little.
fn bytes(count: u64) -> String {
    match count {
        1 => "1 byte".into(),
        _ => format!("{} bytes", thousands(count)),
    }
}

fn thousands(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        _ => format!("{},{:03}", thousands(n / 1000), n % 1000),
    }
}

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
        Error::ManyChanges { added, removed } => format!(
            "{}. It may take a while to open.",
            changed_lines(*added as usize, *removed as usize)
        ),
        Error::MissingObject => "Part of the Git data is not on this computer.".into(),
        Error::NeedsFilter => {
            "Git compares it with the help of another program, and Readtree does not run it.".into()
        }
        Error::UnsupportedRepository => "The format of its Git repository is not supported.".into(),
        Error::Other(message) => message.clone(),
    }
}

/// How the project search is going, and what it left out.
pub fn progress(p: &Progress) -> String {
    if let Some(e) = &p.error {
        return error(e);
    }
    let count = |n: usize, one: &str, many: &str| match n {
        1 => format!("1 {one}"),
        _ => format!("{n} {many}"),
    };
    let mut parts = vec![match (p.hits, p.done) {
        (_, true) if p.more => format!(
            "Showing the first {} results. Type a longer term to see fewer.",
            thousands(p.hits as u64)
        ),
        (0, true) => "No results.".into(),
        (0, false) => "Searching…".into(),
        (hits, done) => format!(
            "{} in {}{}",
            count(hits, "result", "results"),
            count(p.files, "file", "files"),
            if done { "." } else { ", searching…" }
        ),
    }];
    if p.done {
        for (n, why) in [
            (p.large, "skipped because of size."),
            (p.encoding, "skipped because of encoding."),
        ] {
            if n > 0 {
                parts.push(format!("{} {why}", count(n, "file", "files")));
            }
        }
        if p.unread > 0 {
            let what = count(p.unread, "file or folder", "files or folders");
            parts.push(format!("{what} could not be read."));
        }
    }
    parts.join(" ")
}

/// Rounds up, so that a file just over a limit does not show the limit itself.
fn megabytes(bytes: &u64) -> u64 {
    bytes.div_ceil(1024 * 1024)
}
