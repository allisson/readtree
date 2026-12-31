//! Everything Readtree reads from the disk goes through this crate. It writes only its own files, in
//! `settings.rs`, and a file that the person allowed, in `edit.rs`. It uses the network only for the images
//! that the person asks for, in `remote.rs`.
//!
//! The interface names a project by its [`ProjectId`] and a file by its [`RelPath`]. It cannot ask for an
//! absolute path, and every path is checked again on each call. See `docs/spec.md`, section 5.

mod alike;
mod blame;
mod conflict;
mod diff;
mod drafts;
mod edit;
mod find;
mod git;
mod handover;
mod history;
mod image;
mod line;
mod nesting;
mod objects;
mod path;
mod read;
mod reftable;
mod remote;
mod renames;
mod search;
mod session;
mod settings;
mod status;
mod watch;

pub use blame::{Blame, BlamedCommit, Run};
pub use conflict::conflict_lines;
pub use diff::{FileDiff, NotText, Versions};
pub use drafts::Draft;
pub use edit::Allowed;
pub use find::Files;
pub use git::{Branch, Head};
pub use handover::Given;
pub use history::{ChangedFile, Commit, CommitDetails, CommitId, Fork, History};
pub use image::{Image, ImageKind, MAX_BYTES as MAX_IMAGE_BYTES, MAX_PIXELS as MAX_IMAGE_PIXELS};
pub use line::{Line, split_line};
pub use nesting::is_too_complex;
pub use path::{RelPath, web_address};
pub use read::{Entry, Kind};
pub use remote::RemoteImage;
pub use search::{Found, Hit, MAX_HITS, MAX_MATCHES, Matches, Progress, Query, Search};
pub use session::{Opened, Session};
pub use settings::{Language, LineHeight, Settings, TEXT_SIZES, Theme};
pub use status::{Change, ChangeKind, Group, Status};
pub use watch::{Changes, Watch};

use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::{fmt, io};

/// A file over this size opens only after the person agrees (docs/spec.md, section 6).
pub const LARGE_FILE_BYTES: u64 = 50 * 1024 * 1024;

/// A file over this size never opens. On the screen, a file takes about six times its size in memory.
pub const MAX_FILE_BYTES: u64 = 500 * 1024 * 1024;

/// A file over this size cannot be edited (docs/spec.md, section 4.10).
pub const MAX_EDITED_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProjectId(usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound,
    NoPermission,
    /// The path leaves the project, names another computer or is not a valid relative path.
    Outside,
    /// The symbolic links form a cycle.
    LinkCycle,
    NotAFolder,
    NotAFile,
    Binary,
    UnsupportedEncoding,
    /// Over [`LARGE_FILE_BYTES`], and nobody agreed to open it.
    Large(u64),
    /// Over [`MAX_FILE_BYTES`].
    TooLarge(u64),
    /// An image with too many bytes or pixels.
    LargeImage,
    /// It starts as an image, and the rest does not make one.
    DamagedImage,
    /// Too many lines of a file changed, and nobody agreed to open the diff.
    ManyChanges {
        added: u32,
        removed: u32,
    },
    /// An object of Git is not on this computer, as in a partial clone. Nothing downloads it.
    MissingObject,
    /// A tag of a file or of a folder.
    NotACommit,
    /// Comparing the file needs a program that the repository names, and the app does not run it.
    NeedsFilter,
    /// The repository has a format that the app cannot read yet.
    UnsupportedRepository,
    /// The regular expression of a search has a mistake, or would take too much memory. Says which one, in
    /// English.
    InvalidPattern(String),
    /// It is in `.git`, or behind a symbolic link.
    NeverEdited,
    /// Over [`MAX_EDITED_BYTES`].
    TooLargeToEdit(u64),
    /// The system lets the app read the file, and not write in it.
    NotWritable,
    /// The file on the disk is not the one that the person edited.
    Changed,
    /// Saving stopped in the middle, so the file may have only a part of the text. Says why.
    Incomplete(String),
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => Error::NotFound,
            io::ErrorKind::PermissionDenied => Error::NoPermission,
            io::ErrorKind::NotADirectory => Error::NotAFolder,
            io::ErrorKind::IsADirectory => Error::NotAFile,
            _ => Error::Other(e.to_string()),
        }
    }
}

struct Project {
    /// The real path of the folder, without symbolic links.
    root: PathBuf,
    /// The folder as the person named it. A link inside the project may use this name.
    named: PathBuf,
}

/// The projects and the settings.
#[derive(Default)]
pub struct Core {
    /// Every one that was open, and the recent ones.
    projects: RwLock<Vec<Project>>,
    settings: Mutex<Settings>,
    /// The ones in the file. Locked while it is written.
    saved: Mutex<Settings>,
    /// With the recent projects.
    session: Mutex<(Session, Vec<ProjectId>)>,
    /// The text in the file. Locked while it is written.
    saved_session: Mutex<String>,
    /// Text that was not saved, from the last time that the app was open.
    drafts: Mutex<Vec<Draft>>,
    /// The bytes in the file. Locked while it is written.
    saved_drafts: Mutex<Vec<u8>>,
    /// Says to other apps that this one is open. The system releases it when the app ends.
    lock: Mutex<Option<File>>,
}

impl Core {
    /// Opens a folder the person chose in the system folder picker. `picker.rs` in the interface is the
    /// only caller, and a test there keeps it that way.
    pub fn open_picked(&self, folder: &Path) -> Result<ProjectId, Error> {
        self.open(folder)
    }

    fn open(&self, folder: &Path) -> Result<ProjectId, Error> {
        let named = std::path::absolute(folder)?;
        Ok(self.add(real_folder(folder)?, named))
    }

    /// Does not touch the disk.
    fn add(&self, root: PathBuf, named: PathBuf) -> ProjectId {
        let mut projects = self.projects.write().unwrap();
        let at = projects.iter().position(|p| p.root == root);
        ProjectId(at.unwrap_or_else(|| {
            projects.push(Project { root, named });
            projects.len() - 1
        }))
    }

    /// Looks for the folder of a project that comes from the last session or from the recent ones. It may
    /// be gone, or be a link that now leads to another place.
    pub fn check(&self, id: ProjectId) -> Result<(), Error> {
        let root = real_folder(&self.roots(id).1)?;
        self.projects.write().unwrap()[id.0].root = root;
        Ok(())
    }

    /// The name of the project's folder, to show on the screen.
    pub fn name(&self, id: ProjectId) -> String {
        self.with(id, |p| {
            let name = p.root.file_name().unwrap_or(p.root.as_os_str());
            name.to_string_lossy().into_owned()
        })
    }

    /// Where the project is, to show on the screen.
    pub fn folder(&self, id: ProjectId) -> String {
        self.with(id, |p| shorten(&p.named, std::env::home_dir().as_deref()))
    }

    /// Lists one folder: folders first, then by name. It does not read the folders inside it.
    pub fn list(&self, id: ProjectId, folder: &RelPath) -> Result<Vec<Entry>, Error> {
        let (root, named) = self.roots(id);
        read::list(&root, &named, folder)
    }

    /// The branch or the commit of the repository that has the project. `None` without Git.
    pub fn head(&self, id: ProjectId) -> Result<Option<Head>, Error> {
        git::head(&self.roots(id).0)
    }

    /// What changed in the project since the last commit. `None` without Git. It takes time in a large
    /// repository.
    pub fn status(&self, id: ProjectId) -> Result<Option<Status>, Error> {
        status::status(&self.roots(id).0)
    }

    /// The branches and the tags of the repository that has the project. None without Git.
    pub fn branches(&self, id: ProjectId) -> Result<Vec<Branch>, Error> {
        git::branches(&self.roots(id).0)
    }

    /// The commits whose hash starts with `text`, to use in place of a branch. None with fewer than four characters.
    pub fn commits_like(&self, id: ProjectId, text: &str) -> Result<Vec<(Branch, Commit)>, Error> {
        history::commits_like(&self.roots(id).0, text)
    }

    /// Where the commits of a branch start, or the ones of the current one. With `base`, only the ones that
    /// are not in it. `None` without Git, [`Error::NotFound`] when a branch is not there anymore,
    /// and [`Error::NotACommit`] for a tag of something else.
    pub fn history(
        &self,
        id: ProjectId,
        branch: Option<&Branch>,
        base: Option<&Branch>,
    ) -> Result<Option<History>, Error> {
        history::start(&self.roots(id).0, branch, base, None)
    }

    /// The same for the commits that changed a file, from the current one, with the names that it had before.
    /// There may be none.
    pub fn file_history(&self, id: ProjectId, file: &RelPath) -> Result<Option<History>, Error> {
        history::start(&self.roots(id).0, None, None, Some(file))
    }

    /// The next commits. There may be none, and still be more until `is_done`. After an error, `history` stays
    /// at the commit that could not be read.
    pub fn commits(&self, id: ProjectId, history: &mut History) -> Result<Vec<Commit>, Error> {
        history::next(&self.roots(id).0, history)
    }

    /// The message of a commit, and the files that it changed.
    pub fn commit(&self, id: ProjectId, commit: CommitId) -> Result<CommitDetails, Error> {
        history::details(&self.roots(id).0, commit)
    }

    /// The files that are not the same in two commits.
    pub fn changed_files(
        &self,
        id: ProjectId,
        from: CommitId,
        to: CommitId,
    ) -> Result<Vec<ChangedFile>, Error> {
        history::changed_files(&self.roots(id).0, from, to)
    }

    /// Compares two versions of a file that `status`, `commit` or `changed_files` lists. `from` is the old
    /// name that they give, and counts only while the old version has no file with the new one. `large` says
    /// that the person agreed to open a large file, or one with many changes. `ignore_spaces` compares the
    /// lines as `git diff -w` does.
    pub fn diff(
        &self,
        id: ProjectId,
        which: Versions,
        file: &RelPath,
        from: Option<&RelPath>,
        large: bool,
        ignore_spaces: bool,
    ) -> Result<FileDiff, Error> {
        let root = &self.roots(id).0;
        diff::diff(root, which, file, from, large, ignore_spaces)
    }

    /// Reads a file as a commit has it, as text. `large` says that the person agreed to open a large one.
    pub fn read_at(
        &self,
        id: ProjectId,
        commit: CommitId,
        file: &RelPath,
        large: bool,
    ) -> Result<String, Error> {
        diff::text_at(&self.roots(id).0, commit, file, large)
    }

    /// The lines of a file, from zero, that are not in the index. An empty range is the place where lines
    /// went away. `large` says that the person agreed to open a large file.
    pub fn changed_lines(
        &self,
        id: ProjectId,
        file: &RelPath,
        large: bool,
    ) -> Result<Vec<Range<usize>>, Error> {
        diff::changed_lines(&self.roots(id).0, file, large)
    }

    /// Which commit wrote each line of a file, as it is on the disk or, with `at`, as it was in that commit.
    /// `None` without Git, and for a symbolic link. It takes time in a long history. It gives `known` back when nothing changed since that one, and
    /// stops when nothing else holds `wanted`. `large` says that the person agreed to open a large file.
    pub fn blame(
        &self,
        id: ProjectId,
        file: &RelPath,
        at: Option<CommitId>,
        large: bool,
        known: Option<Arc<Blame>>,
        wanted: &Weak<()>,
    ) -> Result<Option<Arc<Blame>>, Error> {
        let root = self.roots(id).0;
        match at {
            Some(commit) => blame::at(&root, file, commit, large, known, wanted),
            None => blame::blame(&root, file, large, known, wanted),
        }
    }

    /// Lists every file of the project, to find one by its name. It takes time in a large project, and stops
    /// when nothing else holds `wanted`.
    pub fn files(&self, id: ProjectId, wanted: &Weak<()>) -> Result<Files, Error> {
        find::files(&self.roots(id).0, wanted)
    }

    /// Searches the files of the project for a text or a regular expression, on other threads. Dropping the result stops it.
    /// It reads only the files whose path has every word of `files`, or all of them without a word.
    pub fn search(&self, id: ProjectId, query: Query, files: &str) -> Search {
        let (root, named) = self.roots(id);
        Search::start(root, named, query, files)
    }

    /// Reads a file as text, following a symbolic link only while it stays in the project. `large` says
    /// that the person agreed to open a large one.
    pub fn read(&self, id: ProjectId, file: &RelPath, large: bool) -> Result<String, Error> {
        let (root, named) = self.roots(id);
        read::read(&root, &named, file, large)
    }

    /// Lets the person edit a file, and gives its text now. It writes nothing. After [`Error::Changed`],
    /// allowing the file again is what lets the person save over the new version.
    pub fn allow(&self, id: ProjectId, file: &RelPath) -> Result<(Allowed, String), Error> {
        let (root, named) = self.roots(id);
        edit::allow(&root, &named, id, file)
    }

    /// Writes `text` in an allowed file, if the disk still has what was read or saved last. The encoding,
    /// the byte order mark and the CRLF line endings stay. After an error, `file` can be saved again.
    pub fn save_file(&self, file: &mut Allowed, text: &str) -> Result<(), Error> {
        let (root, named) = self.roots(file.project);
        file.save(&root, &named, text)
    }

    /// Reads an image to show. An SVG comes without its references to other files. [`Error::Binary`] when the
    /// content is not of an image.
    pub fn image(&self, id: ProjectId, file: &RelPath) -> Result<Image, Error> {
        let (root, named) = self.roots(id);
        image::load(&path::resolve(&root, &named, file)?)
    }

    /// Watches the project folder. It takes time in a large project.
    pub fn watch(&self, id: ProjectId) -> Watch {
        Watch::new(&self.roots(id).0)
    }

    /// Reads a file again if `changes` reach it, or the file that a link leads to. `None` if they do not.
    pub fn read_changed(
        &self,
        id: ProjectId,
        changes: &Changes,
        file: &RelPath,
        large: bool,
    ) -> Option<Result<String, Error>> {
        let (root, named) = self.roots(id);
        let same = !changes.at(file.as_path())
            && path::resolve(&root, &named, file)
                .is_ok_and(|real| real.strip_prefix(&root).is_ok_and(|real| !changes.at(real)));
        (!same).then(|| read::read(&root, &named, file, large))
    }

    fn roots(&self, id: ProjectId) -> (PathBuf, PathBuf) {
        self.with(id, |p| (p.root.clone(), p.named.clone()))
    }

    fn with<R>(&self, id: ProjectId, f: impl FnOnce(&Project) -> R) -> R {
        // An id only comes from `open`, and a closed project keeps its place, so it always exists.
        f(&self.projects.read().unwrap()[id.0])
    }
}

fn real_folder(folder: &Path) -> Result<PathBuf, Error> {
    let root = folder.canonicalize()?;
    match root.is_dir() {
        true => Ok(root),
        false => Err(Error::NotAFolder),
    }
}
/// To show. The folder of the person is `~`, except on Windows, where nobody writes it.
fn shorten(folder: &Path, home: Option<&Path>) -> String {
    let inside = home.filter(|home| !cfg!(windows) && home.parent().is_some());
    match inside.and_then(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest == Path::new("") => "~".into(),
        Some(rest) => format!("~/{}", rest.to_string_lossy()),
        None => folder.to_string_lossy().into_owned(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_the_person_is_short() {
        let short = |folder: &str, home: &str| shorten(Path::new(folder), Some(Path::new(home)));
        assert_eq!(short("/home/ana/code/app", "/home/ana"), "~/code/app");
        assert_eq!(short("/home/ana", "/home/ana"), "~");
        assert_eq!(short("/home/anabel/app", "/home/ana"), "/home/anabel/app");
        assert_eq!(short("/srv/app", "/"), "/srv/app");
    }
}
