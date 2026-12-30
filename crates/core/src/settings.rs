//! The settings of the app, in a text file in the user's configuration folder (docs/spec.md, S2).
//!
//! This is the only code of the core that writes: the settings, the text of the session, from
//! `session.rs`, the drafts, from `drafts.rs`, and what one app leaves for another, from `handover.rs`. The
//! interface gives the values and never the path of a file to write.

use crate::{Core, Error};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Write as _};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// The size of the code and the documents, in pixels.
pub const TEXT_SIZES: RangeInclusive<u8> = 13..=20;

/// The files have short lines, and not many. Anything after this is not read.
const MAX_BYTES: u64 = 1024 * 1024;

const FILE: &str = "settings.txt";

/// Of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    System,
    English,
    /// Of Brazil.
    Portuguese,
}

const LANGUAGES: [(&str, Language); 3] = [
    ("system", Language::System),
    ("en", Language::English),
    ("pt-BR", Language::Portuguese),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

/// How many spaces a tab may take.
const TAB_WIDTHS: [u8; 3] = [2, 4, 8];

/// Each name is the one in the file.
const THEMES: [(&str, Theme); 3] = [
    ("system", Theme::System),
    ("light", Theme::Light),
    ("dark", Theme::Dark),
];

/// The space between the lines of the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineHeight {
    Compact,
    Normal,
    Relaxed,
}

const LINE_HEIGHTS: [(&str, LineHeight); 3] = [
    ("compact", LineHeight::Compact),
    ("normal", LineHeight::Normal),
    ("relaxed", LineHeight::Relaxed),
];

const ON_OFF: [(&str, bool); 2] = [("on", true), ("off", false)];

/// If it opens the projects of the last time.
const STARTS: [(&str, bool); 2] = [("resume", true), ("empty", false)];

/// How a Markdown file opens: formatted, or as its source.
const MARKDOWN: [(&str, bool); 2] = [("reading", true), ("source", false)];

/// If the two versions of a diff are side by side.
const DIFF_FORMATS: [(&str, bool); 2] = [("unified", false), ("side-by-side", true)];

const DIFF_LINES: [(&str, Option<usize>); 3] =
    [("3", Some(3)), ("10", Some(10)), ("whole-file", None)];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub language: Language,
    pub theme: Theme,
    /// One of [`TEXT_SIZES`].
    pub text_size: u8,
    pub line_height: LineHeight,
    pub ligatures: bool,
    /// The app opens with the projects of the last time.
    pub resume: bool,
    /// As the person typed it. Empty is the font of the system.
    pub code_font: String,
    /// The same.
    pub document_font: String,
    pub wrap_lines: bool,
    pub line_numbers: bool,
    /// In spaces: 2, 4 or 8.
    pub tab_width: u8,
    /// Markdown opens formatted, and not as its source.
    pub open_reading: bool,
    pub side_by_side: bool,
    /// The unchanged lines around each change of a diff: 3, 10, or `None` for the whole file.
    pub diff_lines: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::System,
            theme: Theme::System,
            text_size: 14,
            line_height: LineHeight::Normal,
            ligatures: true,
            resume: true,
            code_font: String::new(),
            document_font: String::new(),
            wrap_lines: false,
            line_numbers: true,
            tab_width: 4,
            open_reading: true,
            side_by_side: false,
            diff_lines: Some(3),
        }
    }
}

impl Settings {
    /// Reads `name = value` lines. What it does not understand keeps the default.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        // Notepad may start the file with a byte order mark.
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match name.trim() {
                "language" => set(&mut settings.language, &LANGUAGES, value),
                "theme" => set(&mut settings.theme, &THEMES, value),
                "line-height" => set(&mut settings.line_height, &LINE_HEIGHTS, value),
                "ligatures" => set(&mut settings.ligatures, &ON_OFF, value),
                "when-opened" => set(&mut settings.resume, &STARTS, value),
                "code-font" => settings.code_font = value.into(),
                "document-font" => settings.document_font = value.into(),
                "wrap-lines" => set(&mut settings.wrap_lines, &ON_OFF, value),
                "line-numbers" => set(&mut settings.line_numbers, &ON_OFF, value),
                "open-markdown-in" => set(&mut settings.open_reading, &MARKDOWN, value),
                "diff-format" => set(&mut settings.side_by_side, &DIFF_FORMATS, value),
                "diff-lines" => set(&mut settings.diff_lines, &DIFF_LINES, value),
                "tab-width" => {
                    if let Some(width) = value.parse().ok().filter(|w| TAB_WIDTHS.contains(w)) {
                        settings.tab_width = width;
                    }
                }
                "text-size" => {
                    if let Some(size) = value.parse().ok().filter(|s| TEXT_SIZES.contains(s)) {
                        settings.text_size = size;
                    }
                }
                _ => {}
            }
        }
        settings
    }

    fn to_text(&self) -> String {
        // Another line would be another setting.
        let one_line = |font: &str| font.replace(['\n', '\r'], " ").trim().to_string();
        format!(
            "language = {}\ntheme = {}\ntext-size = {}\nline-height = {}\nligatures = {}\nwhen-opened = {}\n\
             code-font = {}\ndocument-font = {}\nwrap-lines = {}\nline-numbers = {}\n\
             tab-width = {}\nopen-markdown-in = {}\n\
             diff-format = {}\ndiff-lines = {}\n",
            name_of(&LANGUAGES, self.language),
            name_of(&THEMES, self.theme),
            self.text_size,
            name_of(&LINE_HEIGHTS, self.line_height),
            name_of(&ON_OFF, self.ligatures),
            name_of(&STARTS, self.resume),
            one_line(&self.code_font),
            one_line(&self.document_font),
            name_of(&ON_OFF, self.wrap_lines),
            name_of(&ON_OFF, self.line_numbers),
            self.tab_width,
            name_of(&MARKDOWN, self.open_reading),
            name_of(&DIFF_FORMATS, self.side_by_side),
            name_of(&DIFF_LINES, self.diff_lines),
        )
    }
}

/// Without a value of that name, `setting` keeps the one it has.
fn set<T: Copy>(setting: &mut T, values: &[(&str, T)], name: &str) {
    if let Some((_, value)) = values.iter().find(|(n, _)| *n == name) {
        *setting = *value;
    }
}

fn name_of<T: PartialEq>(values: &[(&'static str, T)], value: T) -> &'static str {
    let found = values.iter().find(|(_, v)| *v == value);
    found.expect("every value has a name").0
}

impl Core {
    /// Reads the settings saved before. Without them, or if they cannot be read, uses the defaults.
    pub fn load_settings(&self) -> Settings {
        let text = app_file(FILE).and_then(|f| read_text(&f));
        let settings = text.map(|t| Settings::parse(&t)).unwrap_or_default();
        *self.settings.lock().unwrap() = settings.clone();
        *self.saved.lock().unwrap() = settings.clone();
        settings
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// Changes them only in memory, and says if anything is different. [`Core::save`] writes them.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> bool {
        let mut settings = self.settings.lock().unwrap();
        let old = settings.clone();
        change(&mut settings);
        *settings != old
    }

    /// Writes the settings, the session and the drafts, each one only if it changed. Calls may overlap: the last one
    /// to write has the last change.
    pub fn save(&self) -> Result<(), Error> {
        let (drafts, settings) = (self.save_drafts(), self.save_settings());
        self.save_session().and(settings).and(drafts)
    }

    fn save_settings(&self) -> Result<(), Error> {
        let mut saved = self.saved.lock().unwrap();
        let settings = self.settings();
        if *saved != settings {
            write_text(&app_file(FILE).ok_or(Error::NotFound)?, &settings.to_text())?;
            *saved = settings;
        }
        Ok(())
    }
}

/// A file of the app itself. `None` if the system does not say where the user's folder is.
pub(crate) fn app_file(name: &str) -> Option<PathBuf> {
    // A relative path would depend on the folder where the app starts, which may be a project.
    let folder = |path: Option<OsString>| path.map(PathBuf::from).filter(|p| p.is_absolute());
    let home = || folder(std::env::home_dir().map(PathBuf::into_os_string));
    let config = if cfg!(windows) {
        folder(std::env::var_os("APPDATA"))
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Application Support"))
    } else {
        folder(std::env::var_os("XDG_CONFIG_HOME")).or_else(|| home().map(|h| h.join(".config")))
    };
    Some(config?.join("readtree").join(name))
}

/// `None` if it cannot be read.
pub(crate) fn read_text(file: &Path) -> Option<String> {
    let bytes = read_bytes(file, MAX_BYTES)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The same. Anything after `max` is not read.
pub(crate) fn read_bytes(file: &Path, max: u64) -> Option<Vec<u8>> {
    // Opening a pipe would wait forever.
    if !fs::metadata(file).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = vec![];
    let file = File::open(file).ok()?;
    file.take(max).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

pub(crate) fn write_text(file: &Path, text: &str) -> Result<(), Error> {
    write(file, text.as_bytes(), false)
}

/// Writes a file of the app itself that only the user of the system can read, or erases it without `bytes`.
pub(crate) fn write_private(name: &str, bytes: &[u8]) -> Result<(), Error> {
    let file = app_file(name).ok_or(Error::NotFound)?;
    match bytes.is_empty() {
        false => write(&file, bytes, true),
        true => match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        },
    }
}

fn write(file: &Path, bytes: &[u8], private: bool) -> Result<(), Error> {
    // The person may keep the file somewhere else, with a link here.
    let file = file.canonicalize().unwrap_or_else(|_| file.into());
    fs::create_dir_all(file.parent().ok_or(Error::NotFound)?)?;
    // Another file takes its place only when it is complete, so a crash never leaves half of it.
    let new = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut options = File::options();
    options.write(true).create(true).truncate(true);
    // On Windows, the folder of the person already is only for them.
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt as _;
        // The permissions count only for a new file.
        let _ = fs::remove_file(&new);
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let written = options.open(&new).and_then(|mut f| f.write_all(bytes));
    let done = written.and_then(|()| fs::rename(&new, &file));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    Ok(done?)
}

/// Creates an empty file of the app itself, or opens the one that is there.
pub(crate) fn create_app_file(name: &str) -> Option<File> {
    let file = app_file(name)?;
    fs::create_dir_all(file.parent()?).ok()?;
    let mut options = File::options();
    options.create(true).write(true).truncate(false);
    options.open(file).ok()
}

/// Takes a name, and not a path, so it reaches only the files of the app itself.
pub(crate) fn remove_app_file(name: &str) -> bool {
    app_file(name).is_some_and(|f| fs::remove_file(f).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invalid_value_keeps_only_its_own_default() {
        let read = |text: &str| {
            let s = Settings::parse(text);
            (s.theme, s.text_size)
        };
        assert_eq!(read(""), (Theme::System, 14));
        assert_eq!(read("theme = dark\ntext-size = 20\n"), (Theme::Dark, 20));
        assert_eq!(
            read("\u{feff}theme=light\r\n text-size =13 \r\n"),
            (Theme::Light, 13)
        );
        assert_eq!(read("theme = blue\ntext-size = 20"), (Theme::System, 20));
        let odd = "language = fr\nline-height = tall\nligatures = no\nwhen-opened =\ncode-font = A = B \r\n\
                   document-font = C\nwrap-lines = 1\nline-numbers = none\ntab-width = 3\n\
                   open-markdown-in = both\ndiff-format = split\ndiff-lines = 4";
        let expected = Settings {
            code_font: "A = B".into(),
            document_font: "C".into(),
            ..Default::default()
        };
        assert_eq!(Settings::parse(odd), expected);
        for size in ["12", "21", "-1", "300", "14.5", "", "big"] {
            let text = format!("text-size = {size}\nother = 1\n???\ntheme = dark");
            assert_eq!(read(&text), (Theme::Dark, 14), "{size}");
        }
    }

    #[test]
    fn saves_and_reads_again() {
        let dir = std::env::temp_dir().join(format!("readtree-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let load = |file: &Path| Settings::parse(&read_text(file).unwrap_or_default());
        let save = |file: &Path, settings: Settings| write_text(file, &settings.to_text());
        let file = dir.join("new/readtree/settings.txt");
        assert_eq!(load(&file), Settings::default());
        let mut settings = Settings::default();
        for text_size in TEXT_SIZES {
            settings.language = LANGUAGES[usize::from(text_size % 3)].1;
            settings.theme = THEMES[usize::from(text_size % 3)].1;
            settings.line_height = LINE_HEIGHTS[usize::from(text_size % 3)].1;
            settings.text_size = text_size;
            settings.ligatures = text_size % 2 == 0;
            settings.resume = text_size % 4 < 2;
            settings.code_font = format!("Font {text_size}");
            settings.document_font = format!("Other {text_size}");
            settings.wrap_lines = text_size % 4 == 1;
            settings.line_numbers = text_size % 3 == 1;
            settings.tab_width = TAB_WIDTHS[usize::from(text_size % 3)];
            settings.open_reading = text_size % 4 == 2;
            settings.side_by_side = text_size % 4 == 3;
            settings.diff_lines = DIFF_LINES[usize::from(text_size % 3)].1;
            save(&file, settings.clone()).unwrap();
            assert_eq!(load(&file), settings);
        }
        // A name never becomes another setting.
        settings.code_font = " Fira\nCode\r\ntheme = light ".into();
        settings.document_font = "Lora\ntheme = light".into();
        settings.theme = Theme::Dark;
        save(&file, settings.clone()).unwrap();
        settings.code_font = "Fira Code  theme = light".into();
        settings.document_font = "Lora theme = light".into();
        assert_eq!(load(&file), settings);
        let names = || fs::read_dir(file.parent().unwrap()).unwrap().count();
        assert_eq!(names(), 1, "only the settings are left");

        fs::write(&file, b"\xff\xfe\0theme").unwrap();
        assert_eq!(load(&file), Settings::default());
        // A folder in its place stops nothing, and leaves nothing behind.
        fs::remove_file(&file).unwrap();
        fs::create_dir_all(file.join("inside")).unwrap();
        assert_eq!(load(&file), Settings::default());
        assert!(save(&file, Settings::default()).is_err());
        assert_eq!(names(), 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let secret = dir.join("secret");
            fs::write(&secret, "old").unwrap();
            write(&secret, b"new", true).unwrap();
            let mode = fs::metadata(&secret).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);

            let (link, real) = (dir.join("link.txt"), dir.join("real.txt"));
            fs::write(&real, "").unwrap();
            std::os::unix::fs::symlink(&real, &link).unwrap();
            let settings = Settings {
                theme: Theme::Dark,
                ..Default::default()
            };
            save(&link, settings.clone()).unwrap();
            assert!(link.is_symlink());
            assert_eq!(load(&real), settings);
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
