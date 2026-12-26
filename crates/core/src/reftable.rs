//! Finds one reference in a repository that keeps them in the reftable format (docs/spec.md, section 4.4).
//!
//! The format: <https://git-scm.com/docs/reftable>. Every number here comes from the project, so no read may
//! go past the end of the bytes.

use crate::Error;
use crate::git::{Target, name_target, read};
use gix::ObjectId;
use gix::bstr::ByteSlice;
use std::path::Path;

/// shortcut: Git joins the tables when there are a few dozen. More than this is refused, so that a list made
/// to waste time ends. Raise it if someone turned that off.
const MAX_TABLES: usize = 1000;

enum Found {
    Is(Target),
    /// A newer table can only hide what an older one has.
    Deleted,
}

/// `git_dir` is the one of the worktree for `HEAD`, and the common one for a branch.
pub(crate) fn find(git_dir: &Path, name: &[u8]) -> Result<Option<Target>, Error> {
    let folder = git_dir.join("reftable");
    let mut result = find_once(&folder, name);
    // Git may join tables and delete the old ones between the reading of the list and of a table.
    for _ in 0..2 {
        if result.is_ok() {
            break;
        }
        result = find_once(&folder, name);
    }
    result
}

fn find_once(folder: &Path, name: &[u8]) -> Result<Option<Target>, Error> {
    let list = read(&folder.join("tables.list"))?.ok_or_else(invalid)?;
    let tables: Vec<_> = list.lines().take(MAX_TABLES + 1).collect();
    if tables.len() > MAX_TABLES {
        return Err(invalid());
    }
    // The newest is the last one.
    for table in tables.into_iter().rev() {
        let file = table.to_str().map_err(|_| invalid())?;
        // Only the names that Git gives, which have no folder, drive or device.
        let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
        if !file.starts_with('0') || !file.ends_with(".ref") || !file.chars().all(is_plain) {
            return Err(invalid());
        }
        let bytes = read(&folder.join(file))?.ok_or(Error::NotFound)?;
        match find_in(&bytes, name)? {
            Some(Found::Is(target)) => return Ok(Some(target)),
            Some(Found::Deleted) => return Ok(None),
            None => {}
        }
    }
    Ok(None)
}

/// shortcut: it reads the references in order, without the index of the table. Use the index if a repository
/// with a very large number of branches is slow.
fn find_in(table: &[u8], wanted: &[u8]) -> Result<Option<Found>, Error> {
    let mut start = Bytes(table);
    if start.take(4)? != b"REFT" {
        return Err(invalid());
    }
    let version = start.number(1)?;
    let block_size = start.number(3)?;
    // The first and the last update.
    start.take(16)?;
    let hash_len = match version {
        1 => 20,
        2 => match start.take(4)? {
            b"sha1" => 20,
            b"s256" => 32,
            _ => return Err(invalid()),
        },
        _ => return Err(invalid()),
    };

    // The header is part of the first block.
    let mut header = table.len() - start.0.len();
    let mut rest = table;
    loop {
        let mut block = Bytes(rest);
        block.take(header)?;
        // The references come first. After them there is always something else, at least the end of the table.
        if block.take(1)? != b"r" {
            return Ok(None);
        }
        let len = block.number(3)?;
        let records = rest.get(header + 4..len).ok_or_else(invalid)?;
        // The last two bytes say how many places to start from there are, of three bytes each.
        let (records, places) = records.split_last_chunk().ok_or_else(invalid)?;
        let places = usize::from(u16::from_be_bytes(*places)) * 3;
        let records = records.len().checked_sub(places).ok_or_else(invalid)?;
        if let Some(found) = find_in_block(&rest[header + 4..][..records], wanted, hash_len)? {
            return Ok(Some(found));
        }
        // Zeros may complete the block.
        let is_padded = len < block_size && rest.get(len) == Some(&0);
        let end = if is_padded { block_size } else { len };
        rest = rest.get(end..).ok_or_else(invalid)?;
        header = 0;
    }
}

fn find_in_block(records: &[u8], wanted: &[u8], hash_len: usize) -> Result<Option<Found>, Error> {
    let mut records = Bytes(records);
    let mut name = vec![];
    while !records.0.is_empty() {
        // Each name has only what is different from the one before.
        let same = records.varint()?;
        let rest = records.varint()?;
        if same > name.len() {
            return Err(invalid());
        }
        name.truncate(same);
        name.extend_from_slice(records.take(rest >> 3)?);
        // The number of the update.
        records.varint()?;
        let found = match rest & 7 {
            0 => Found::Deleted,
            kind @ (1 | 2) => {
                let id = ObjectId::try_from(records.take(hash_len)?).map_err(|_| invalid())?;
                if kind == 2 {
                    // Where an annotated tag leads.
                    records.take(hash_len)?;
                }
                Found::Is(Target::Commit(id))
            }
            3 => {
                let len = records.varint()?;
                let target = records.take(len)?;
                if name != wanted {
                    continue;
                }
                Found::Is(name_target(target)?)
            }
            _ => return Err(invalid()),
        };
        if name == wanted {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

fn invalid() -> Error {
    Error::Other("the references of the repository are not valid".into())
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let (taken, rest) = self.0.split_at_checked(len).ok_or_else(invalid)?;
        self.0 = rest;
        Ok(taken)
    }

    fn number(&mut self, len: usize) -> Result<usize, Error> {
        let bytes = self.take(len)?;
        Ok(bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b)))
    }

    /// Seven bits in each byte. Each byte after the first also adds one, so no number has two forms.
    fn varint(&mut self) -> Result<usize, Error> {
        let mut byte = self.number(1)?;
        let mut value = byte & 0x7f;
        while byte & 0x80 != 0 {
            byte = self.number(1)?;
            value = (value + 1).checked_mul(0x80).ok_or_else(invalid)? + (byte & 0x7f);
        }
        Ok(value)
    }
}
