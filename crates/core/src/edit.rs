//! Saves a file that the person allowed. Nothing else in the core writes in a project (docs/spec.md,
//! section 4.10).

use crate::path::{RelPath, resolve};
use crate::{Error, MAX_EDITED_BYTES, ProjectId, read};
use std::fs::{self, File};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

/// The byte order marks that `decode` accepts.
const MARKS: [&[u8]; 3] = [UTF16_LE, UTF16_BE, b"\xEF\xBB\xBF"];
const UTF16_LE: &[u8] = b"\xFF\xFE";
const UTF16_BE: &[u8] = b"\xFE\xFF";

/// The permission to edit one file, which only [`crate::Core::allow`] gives.
#[derive(Clone, Debug)]
pub struct Allowed {
    pub(crate) project: ProjectId,
    file: RelPath,
    /// What the disk must still have when the file is saved.
    pub(crate) known: Vec<u8>,
    mark: &'static [u8],
    /// Every line ended with CRLF, so the new ones do too.
    pub(crate) crlf: bool,
}

pub(crate) fn allow(
    root: &Path,
    named: &Path,
    project: ProjectId,
    file: &RelPath,
) -> Result<(Allowed, String), Error> {
    let real = find(root, named, file)?;
    let known = read::load_bytes(&real, MAX_EDITED_BYTES).map_err(|e| match e {
        Error::Large(size) | Error::TooLarge(size) => Error::TooLargeToEdit(size),
        e => e,
    })?;
    let text = read::decode(known.clone())?;
    // Says now that the file cannot be saved, and not after the person wrote.
    open(&real)?;
    let crlf = text.contains('\n') && text.matches('\n').count() == text.matches("\r\n").count();
    Ok((Allowed::new(project, file.clone(), known, crlf), text))
}

impl Allowed {
    pub(crate) fn new(project: ProjectId, file: RelPath, known: Vec<u8>, crlf: bool) -> Self {
        let mark = MARKS.into_iter().find(|m| known.starts_with(m));
        Self {
            project,
            file,
            known,
            mark: mark.unwrap_or_default(),
            crlf,
        }
    }

    pub fn path(&self) -> &RelPath {
        &self.file
    }

    /// What the file had when it was read or saved last. A save that stopped in the middle may leave no text.
    pub fn text(&self) -> Result<String, Error> {
        read::decode(self.known.clone())
    }

    /// Whether both came from the same bytes on the disk.
    pub fn is_same_version(&self, other: &Self) -> bool {
        self.known == other.known
    }

    pub(crate) fn save(&mut self, root: &Path, named: &Path, text: &str) -> Result<(), Error> {
        let new = self.encode(text)?;
        let mut file = open(&find(root, named, &self.file)?)?;
        if self.read(&mut file)? != self.known {
            return Err(Error::Changed);
        }
        if new == self.known {
            return Ok(());
        }
        if let Err(e) = write(&mut file, &new) {
            // What is there now is ours, so that the person can try again.
            let left = self.read(&mut file)?;
            let touched = left != self.known;
            self.known = left;
            if self.known != new {
                return Err(match touched {
                    true => Error::Incomplete(e.to_string()),
                    false => e.into(),
                });
            }
        }
        self.known = new;
        Ok(())
    }

    fn read(&self, file: &mut File) -> Result<Vec<u8>, Error> {
        file.rewind()?;
        let mut bytes = vec![];
        file.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    fn encode(&self, text: &str) -> Result<Vec<u8>, Error> {
        let text = match self.crlf {
            true => text.replace("\r\n", "\n").replace('\n', "\r\n"),
            false => text.to_owned(),
        };
        let mut bytes = self.mark.to_vec();
        match self.mark {
            UTF16_LE => bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
            UTF16_BE => bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
            _ => bytes.extend(text.as_bytes()),
        }
        // A zero, for example, would make it a binary file, which the app does not open again.
        match read::decode(bytes.clone())? == text {
            true => Ok(bytes),
            false => Err(Error::UnsupportedEncoding),
        }
    }
}

/// The file on the disk, or why it can never be edited.
fn find(root: &Path, named: &Path, file: &RelPath) -> Result<PathBuf, Error> {
    let real = resolve(root, named, file)?;
    if real != file.under(root) {
        return Err(Error::NeverEdited);
    }
    // The system may accept `.GIT`, or `GIT~1` on Windows. This gives the name on the disk. The project may
    // also be a folder inside `.git`.
    let on_disk = real.canonicalize()?;
    match on_disk.iter().any(|n| n.eq_ignore_ascii_case(".git")) {
        true => Err(Error::NeverEdited),
        false => Ok(real),
    }
}

/// Opens a file that is there. It does not create one, and changes nothing.
///
/// shortcut: as in `resolve`, a program that swaps the file or a folder for a link after `find` could lead the
/// write to another file. Open each part relative to its folder handle if that ever matters.
fn open(real: &Path) -> Result<File, Error> {
    // Checked before opening, as in `read.rs`.
    if !fs::symlink_metadata(real)?.is_file() {
        return Err(Error::NotAFile);
    }
    let opened = File::options().read(true).write(true).open(real);
    opened.map_err(|e| match e.into() {
        Error::NoPermission => Error::NotWritable,
        e => e,
    })
}

/// In the file itself, so that its permissions, its owner and its hard links stay.
fn write(file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
    file.rewind()?;
    file.write_all(bytes)?;
    file.set_len(bytes.len() as u64)?;
    file.sync_all()
}
