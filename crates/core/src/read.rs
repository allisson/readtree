//! Lists folders and reads files.

use crate::path::{RelPath, is_link, resolve};
use crate::{Error, LARGE_FILE_BYTES, MAX_FILE_BYTES, git};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    LinkToFile,
    /// Shows in the tree but does not expand, so there are no cycles.
    LinkToFolder,
    /// Points outside the project or to another computer. It is not followed.
    LinkOutside,
    /// The target does not exist, or the links form a cycle.
    LinkBroken,
    /// A pipe, a socket or a device. Reading one could wait forever.
    Special,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: RelPath,
    pub kind: Kind,
    /// Git ignores it, and it is not tracked.
    pub ignored: bool,
}

pub(crate) fn list(root: &Path, named: &Path, folder: &RelPath) -> Result<Vec<Entry>, Error> {
    if is_link(root, folder)? {
        return Err(Error::NotAFolder);
    }
    let real = resolve(root, named, folder)?;
    let mut entries = vec![];
    for item in fs::read_dir(&real)? {
        let item = item?;
        let name = item.file_name();
        if name == ".git" {
            continue;
        }
        let path = folder.child(&name);
        let kind = kind(root, named, &path, item.file_type()?);
        let name = name.to_string_lossy().into_owned();
        entries.push(Entry {
            name,
            path,
            kind,
            ignored: false,
        });
    }
    // Without the rules, the folder still shows, with nothing dimmed.
    let _ = git::mark_ignored(&real, &mut entries);
    entries.sort_by_cached_key(|e| order(e.kind == Kind::Folder, &e.name));
    Ok(entries)
}

/// The order of the tree: folders first, then by name.
pub(crate) fn order(is_folder: bool, name: &str) -> (bool, String, String) {
    (!is_folder, name.to_lowercase(), name.to_owned())
}

fn kind(root: &Path, named: &Path, path: &RelPath, own: fs::FileType) -> Kind {
    if own.is_dir() {
        return Kind::Folder;
    }
    if own.is_file() {
        return Kind::File;
    }
    if !own.is_symlink() {
        return Kind::Special;
    }
    match resolve(root, named, path).and_then(|real| Ok(fs::symlink_metadata(real)?)) {
        Ok(target) if target.is_dir() => Kind::LinkToFolder,
        Ok(target) if target.is_file() => Kind::LinkToFile,
        Ok(_) => Kind::Special,
        Err(Error::Outside) => Kind::LinkOutside,
        Err(_) => Kind::LinkBroken,
    }
}

pub(crate) fn read(
    root: &Path,
    named: &Path,
    file: &RelPath,
    large: bool,
) -> Result<String, Error> {
    load(&resolve(root, named, file)?, limit(large))
}

/// `large` says that the person agreed to open a large file.
pub(crate) fn limit(large: bool) -> u64 {
    match large {
        true => MAX_FILE_BYTES,
        false => LARGE_FILE_BYTES,
    }
}

/// Reads a file that `resolve` found, as text.
pub(crate) fn load(real: &Path, limit: u64) -> Result<String, Error> {
    decode(load_bytes(real, limit)?)
}

/// Over `limit`, only the start of the file is read, to tell a binary one.
pub(crate) fn load_bytes(real: &Path, limit: u64) -> Result<Vec<u8>, Error> {
    // Checked before opening, because opening a pipe waits for someone to write to it.
    let meta = fs::symlink_metadata(real)?;
    if !meta.is_file() {
        return Err(Error::NotAFile);
    }
    let open = File::open(real)?;
    if let Err(refused) = check_size(meta.len(), limit) {
        // Nobody should agree to open a large file only to read that it is binary.
        return Err(match starts_binary(open)? {
            true => Error::Binary,
            false => refused,
        });
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    // The file can grow after the check above.
    open.take(limit + 1).read_to_end(&mut bytes)?;
    check_size(bytes.len() as u64, limit)?;
    Ok(bytes)
}

/// If the first 8 KB show a binary file.
pub(crate) fn starts_binary(file: impl Read) -> Result<bool, Error> {
    let mut start = vec![];
    file.take(8 * 1024).read_to_end(&mut start)?;
    Ok(decode(start) == Err(Error::Binary))
}

pub(crate) fn check_size(size: u64, limit: u64) -> Result<(), Error> {
    match size {
        _ if size > MAX_FILE_BYTES => Err(Error::TooLarge(size)),
        _ if size > limit => Err(Error::Large(size)),
        _ => Ok(()),
    }
}

/// UTF-8, or UTF-16 with a byte order mark (docs/spec.md, section 4.2).
pub(crate) fn decode(bytes: Vec<u8>) -> Result<String, Error> {
    let utf16 = |unit: fn([u8; 2]) -> u16| {
        let (pairs, rest) = bytes[2..].as_chunks::<2>();
        let units = pairs.iter().map(|p| unit(*p));
        let text = char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .ok();
        // UTF-32 starts with the same mark, and then every other character would be a zero.
        text.filter(|text| rest.is_empty() && !text.contains('\0'))
            .ok_or(Error::UnsupportedEncoding)
    };
    match bytes.as_slice() {
        [0xFF, 0xFE, ..] => utf16(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => utf16(u16::from_be_bytes),
        b if b.contains(&0) => Err(Error::Binary),
        [0xEF, 0xBB, 0xBF, rest @ ..] => {
            let text = std::str::from_utf8(rest).map_err(|_| Error::UnsupportedEncoding)?;
            Ok(text.to_owned())
        }
        _ => String::from_utf8(bytes).map_err(|_| Error::UnsupportedEncoding),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_supported_encodings_only() {
        let ok = |b: &[u8]| decode(b.to_vec()).unwrap();
        assert_eq!(ok("olá".as_bytes()), "olá");
        assert_eq!(ok(b"\xEF\xBB\xBFa"), "a");
        assert_eq!(ok(b"\xFF\xFEa\0\xE1\0"), "aá");
        assert_eq!(ok(b"\xFE\xFF\0a\0\xE1"), "aá");
        assert_eq!(ok(b""), "");
        assert_eq!(decode(b"a\0b".to_vec()), Err(Error::Binary));
        for bad in [
            &b"ol\xE1"[..],
            b"\xFF\xFEa",
            b"\xFF\xFE\0\xD8",
            b"\xFF\xFE\0\0a\0\0\0",
        ] {
            assert_eq!(decode(bad.to_vec()), Err(Error::UnsupportedEncoding));
        }
    }
}
