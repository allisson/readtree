//! Paths inside a project, and the rules for symbolic links (docs/spec.md, sections 4.2 and 5).

use crate::Error;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::{fmt, fs, io};

/// A path inside a project: names only, with no `..`, drive or root. Empty for the project folder itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RelPath(PathBuf);

impl RelPath {
    pub fn root() -> Self {
        Self::default()
    }

    /// Checks a path that came as text, such as an address in a document. It does not touch the disk.
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.contains('\0') || is_rooted(text) {
            return Err(Error::Outside);
        }
        let mut path = PathBuf::new();
        for part in Path::new(text).components() {
            match part {
                Component::Normal(name) if is_plain(name) => path.push(name),
                Component::CurDir => {}
                _ => return Err(Error::Outside),
            }
        }
        Ok(Self(path))
    }

    /// Where an address in this file leads, and what it has after the `#`. It does not touch the disk.
    pub fn follow(&self, address: &str) -> Result<(Self, Option<String>), Error> {
        let (address, section) = match address.split_once('#') {
            Some((address, section)) => (address, Some(decoded(section))),
            None => (address, None),
        };
        // What comes after the `?` is for a server.
        let address = address.split('?').next().unwrap_or_default();
        if address.is_empty() {
            return Ok((self.clone(), section));
        }
        // Something such as `https:`, or a disk of Windows.
        let start = address.split('/').next().unwrap_or_default();
        let address = decoded(address);
        if start.contains(':') || is_rooted(&address) {
            return Err(Error::Outside);
        }
        let mut path = self.0.parent().map(Path::to_path_buf).unwrap_or_default();
        for part in address.split('/') {
            if part == ".." {
                if !path.pop() {
                    return Err(Error::Outside);
                }
            } else {
                path.push(Self::parse(part)?.0);
            }
        }
        // `push` leaves a separator at the end after an empty part.
        Ok((Self(path.components().collect()), section))
    }

    /// Adds a name that came from listing the folder, so it is a single name already.
    pub(crate) fn child(&self, name: &OsStr) -> Self {
        Self(self.0.join(name))
    }

    /// The path on the disk, with no check. Only for a path that came from listing the folders.
    pub(crate) fn under(&self, root: &Path) -> PathBuf {
        root.join(&self.0)
    }

    pub(crate) fn as_path(&self) -> &Path {
        &self.0
    }

    /// It is `other`, or something inside it.
    pub fn starts_with(&self, other: &Self) -> bool {
        self.0.starts_with(&other.0)
    }

    /// The last name, as it is on the disk. Empty for the project folder.
    pub(crate) fn file_name(&self) -> &OsStr {
        self.0.file_name().unwrap_or_default()
    }

    /// The last name, to show on the screen. Empty for the project folder.
    pub fn name(&self) -> String {
        self.0
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut sep = "";
        for part in self.0.iter() {
            write!(f, "{sep}{}", part.to_string_lossy())?;
            sep = "/";
        }
        Ok(())
    }
}

/// The address of a link to open outside the app, ready for the system. `None` for any other link.
///
/// Windows puts it in the command line of the browser, where a quote would end it. So every character that
/// has no place in an address becomes its `%22`.
pub fn web_address(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once(':')?;
    let scheme = scheme.to_ascii_lowercase();
    let host = || rest.strip_prefix("//")?.chars().next();
    let complete = match scheme.as_str() {
        "http" | "https" => host().is_some_and(|c| !"/\\?#".contains(c)),
        "mailto" => !rest.is_empty(),
        _ => false,
    };
    if !complete {
        return None;
    }
    let mut found = scheme + ":";
    for byte in rest.bytes() {
        match byte.is_ascii_alphanumeric() || b"-._~:/?#[]@!$&'()*+,;=%".contains(&byte) {
            true => found.push(byte.into()),
            false => found.push_str(&format!("%{byte:02X}")),
        }
    }
    Some(found)
}

/// Changes each `%20` of an address into the character it stands for.
fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let digit = |at: usize| (*after.get(at)? as char).to_digit(16);
        let byte;
        (byte, rest) = match (first, digit(0), digit(1)) {
            (b'%', Some(high), Some(low)) => ((high * 16 + low) as u8, &after[2..]),
            _ => (first, after),
        };
        bytes.push(byte);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Starts at the root of a disk or names another computer, in the syntax of any system.
fn is_rooted(text: &str) -> bool {
    text.starts_with(['/', '\\'])
}

/// On Windows, `file:stream` opens a hidden stream of the file, and `C:file` another folder.
fn is_plain(name: &OsStr) -> bool {
    !cfg!(windows) || !name.to_string_lossy().contains(':')
}

/// The disk path of `rel`, following symbolic links that stay inside the project.
///
/// Each part is looked up without following it, and the target of a link is checked as text before any
/// other disk call. So a link to another computer never makes the system connect to it.
///
/// shortcut: a program that swaps a folder for a link between this check and the read could still lead
/// outside. Open each part relative to its folder handle if that ever matters.
pub(crate) fn resolve(root: &Path, named: &Path, rel: &RelPath) -> Result<PathBuf, Error> {
    let mut todo: Vec<OsString> = rel.0.iter().rev().map(OsString::from).collect();
    let mut real = root.to_path_buf();
    let mut depth = 0;
    let mut links = 0;
    while let Some(part) = todo.pop() {
        if part == ".." {
            if depth == 0 {
                return Err(Error::Outside);
            }
            real.pop();
            depth -= 1;
            continue;
        }
        real.push(&part);
        depth += 1;
        if !fs::symlink_metadata(&real)?.is_symlink() {
            continue;
        }
        links += 1;
        if links > 40 {
            return Err(Error::LinkCycle);
        }
        let target = fs::read_link(&real)?;
        let (absolute, parts) = check_target(root, named, &target)?;
        if absolute {
            real = root.to_path_buf();
            depth = 0;
        } else {
            real.pop();
            depth -= 1;
        }
        todo.extend(parts.into_iter().rev());
    }
    Ok(real)
}

/// Splits the target of a link into names, or refuses it. The flag says that they start at the project.
fn check_target(root: &Path, named: &Path, target: &Path) -> Result<(bool, Vec<OsString>), Error> {
    let target = without_verbatim(target);
    let inside = [root, named]
        .iter()
        .find_map(|base| target.strip_prefix(without_verbatim(base)).ok());
    if inside.is_none() && is_rooted(&target.to_string_lossy()) {
        return Err(Error::Outside);
    }
    let mut parts = vec![];
    for part in inside.unwrap_or(target).components() {
        match part {
            Component::Normal(name) if is_plain(name) => parts.push(name.to_os_string()),
            Component::ParentDir => parts.push("..".into()),
            Component::CurDir => {}
            _ => return Err(Error::Outside),
        }
    }
    Ok((inside.is_some(), parts))
}

/// Windows writes the same local path as `C:\x` and `\\?\C:\x`. Leaves any other path as it is.
fn without_verbatim(path: &Path) -> &Path {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => Path::new(rest),
        _ => path,
    }
}

/// Names another computer, in the syntax of Windows or of any other system.
pub(crate) fn is_remote(path: &Path) -> bool {
    let text = without_verbatim(path).to_string_lossy();
    let slash = |c: Option<char>| matches!(c, Some('/' | '\\'));
    let mut chars = text.chars();
    text.starts_with(r"\??\") || slash(chars.next()) && slash(chars.next())
}

/// The real path of a file that Git uses, which may be outside the project. Like [`resolve`], it never
/// makes the system connect to another computer because of a link.
pub(crate) fn local(path: &Path) -> Result<PathBuf, Error> {
    let split = |path: &Path| {
        let (names, start): (Vec<_>, Vec<_>) = path
            .components()
            .partition(|c| !matches!(c, Component::Prefix(_) | Component::RootDir));
        let names = names.iter().rev().map(|c| c.as_os_str().to_os_string());
        (PathBuf::from_iter(start), names.collect::<Vec<_>>())
    };
    let (mut real, mut todo) = split(path);
    let mut links = 0;
    while let Some(part) = todo.pop() {
        if part == ".." {
            real.pop();
            continue;
        }
        real.push(&part);
        if !fs::symlink_metadata(&real)?.is_symlink() {
            continue;
        }
        links += 1;
        if links > 40 {
            return Err(Error::LinkCycle);
        }
        let target = fs::read_link(&real)?;
        if is_remote(&target) {
            return Err(Error::Outside);
        }
        real.pop();
        let (start, names) = split(&target);
        real.push(start);
        todo.extend(names);
    }
    Ok(real)
}

/// True when `rel` itself is a symbolic link.
pub(crate) fn is_link(root: &Path, rel: &RelPath) -> io::Result<bool> {
    Ok(!rel.0.as_os_str().is_empty() && fs::symlink_metadata(root.join(&rel.0))?.is_symlink())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_that_leaves_the_project_is_refused() {
        for bad in [
            "..",
            "../x",
            "a/../../x",
            "a/..",
            "/etc/passwd",
            "//host/share",
            r"\\host\share",
            r"\x",
            r"\\?\C:\x",
            "a\0b",
        ] {
            assert_eq!(RelPath::parse(bad), Err(Error::Outside), "{bad:?}");
        }
        #[cfg(windows)]
        for bad in [r"C:\x", "C:x", "a:stream", r"a\..\..\x"] {
            assert_eq!(RelPath::parse(bad), Err(Error::Outside), "{bad:?}");
        }
        assert_eq!(RelPath::parse("./a//b.rs").unwrap().to_string(), "a/b.rs");
        assert_eq!(RelPath::parse("").unwrap(), RelPath::root());
    }

    #[test]
    fn an_address_leads_only_inside_the_project() {
        let file = RelPath::parse("docs/guide/start.md").unwrap();
        for (address, path, section) in [
            ("next.md", "docs/guide/next.md", None),
            ("./next.md#a-b", "docs/guide/next.md", Some("a-b")),
            ("../../README.md?raw=true#x", "README.md", Some("x")),
            ("../my%20file%2Emd", "docs/my file.md", None),
            ("100%.md#%C3%A9", "docs/guide/100%.md", Some("é")),
            ("#here", "docs/guide/start.md", Some("here")),
            ("", "docs/guide/start.md", None),
            ("img//a.png", "docs/guide/img/a.png", None),
            ("more/", "docs/guide/more", None),
            ("../..", "", None),
        ] {
            let (found, at) = file.follow(address).unwrap();
            assert_eq!((&*found.to_string(), at.as_deref()), (path, section));
        }
        for bad in [
            "../../../x",
            "..%2F..%2F..%2Fx",
            "%2e%2e/../../x",
            "/README.md",
            "//host/x.png",
            "%2F%2Fhost/x.png",
            r"\\host\x.png",
            "%5C%5Chost%5Cx.png",
            r"a/\\host\x.png",
            "https://example.com/x",
            "HTTPS:x",
            "file:///etc/passwd",
            "javascript:x",
            "C:/x",
            "C:x",
            "a%00b",
        ] {
            assert_eq!(file.follow(bad), Err(Error::Outside), "{bad:?}");
        }
        #[cfg(windows)]
        for bad in [r"..\..\..\x", "a%3Astream", r"a\..\..\x"] {
            assert_eq!(file.follow(bad), Err(Error::Outside), "{bad:?}");
        }
    }

    #[test]
    fn only_the_web_and_mail_open_outside() {
        for (address, found) in [
            (
                "https://a.example/b?c=d&e=%20#f",
                "https://a.example/b?c=d&e=%20#f",
            ),
            ("HTTP://[::1]:80", "http://[::1]:80"),
            (
                "mailto:a@b.example?subject=Hi",
                "mailto:a@b.example?subject=Hi",
            ),
            ("https://a.example/é x", "https://a.example/%C3%A9%20x"),
            (
                "https://a.example/\" --run \\\n\u{202e}",
                "https://a.example/%22%20--run%20%5C%0A%E2%80%AE",
            ),
        ] {
            assert_eq!(web_address(address).as_deref(), Some(found));
        }
        for bad in [
            "",
            "a.md",
            "//a.example",
            "https",
            "https:",
            "https:a.example",
            "https://",
            "https:///a.example",
            r"https://\\host\share",
            " https://a.example",
            "java\nscript:x",
            "javascript:x",
            "data:text/html,x",
            "file:///etc/passwd",
            "ms-msdt:/id",
            "vscode://file/x",
            "view-source:https://a.example",
            "C:/x.exe",
            "mailto:",
        ] {
            assert_eq!(web_address(bad), None, "{bad:?}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_link_to_another_computer_is_never_followed() {
        let dir = std::env::temp_dir().join(format!("readtree-local-{}", std::process::id()));
        fs::create_dir_all(dir.join("a")).unwrap();
        fs::write(dir.join("a/file"), "").unwrap();
        for (target, name) in [("a", "ok"), ("//192.0.2.1/share", "out"), ("loop", "loop")] {
            std::os::unix::fs::symlink(target, dir.join(name)).unwrap();
        }
        let found = local(&dir.join("ok/../ok/file"));
        let results = [local(&dir.join("out/x")), local(&dir.join("loop"))];
        fs::remove_dir_all(&dir).unwrap();
        assert!(found.unwrap().ends_with("a/file"));
        assert_eq!(results, [Err(Error::Outside), Err(Error::LinkCycle)]);
        for (path, remote) in [
            (r"\\host\x", true),
            ("//host/x", true),
            (r"\\?\UNC\host\x", true),
            (r"\??\UNC\host\x", true),
            (r"\\?\C:\x", false),
            ("C:/x", false),
            ("/x", false),
            ("../x", false),
        ] {
            assert_eq!(is_remote(Path::new(path)), remote, "{path}");
        }
    }
}
