//! The settings of the app, in a text file in the user's configuration folder (docs/spec.md, S2).
//!
//! This is the only code of the core that writes: the settings, the text of the session, from
//! `session.rs`, and what one app leaves for another, from `handover.rs`. The interface gives the values
//! and never the path of a file to write.

use crate::{Core, Error};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// The size of the code and the documents, in pixels.
pub const TEXT_SIZES: RangeInclusive<u8> = 13..=20;

/// The files have short lines, and not many. Anything after this is not read.
const MAX_BYTES: u64 = 1024 * 1024;

const FILE: &str = "settings.txt";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

/// Each name is the one in the file.
const THEMES: [(&str, Theme); 3] = [
    ("system", Theme::System),
    ("light", Theme::Light),
    ("dark", Theme::Dark),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub theme: Theme,
    /// One of [`TEXT_SIZES`].
    pub text_size: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            text_size: 14,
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
                "theme" => {
                    if let Some((_, theme)) = THEMES.iter().find(|(name, _)| *name == value) {
                        settings.theme = *theme;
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

    fn to_text(self) -> String {
        let theme = THEMES.iter().find(|(_, theme)| *theme == self.theme);
        let theme = theme.expect("every theme has a name").0;
        format!("theme = {theme}\ntext-size = {}\n", self.text_size)
    }
}

impl Core {
    /// Reads the settings saved before. Without them, or if they cannot be read, uses the defaults.
    pub fn load_settings(&self) -> Settings {
        let text = app_file(FILE).and_then(|f| read_text(&f));
        let settings = text.map(|t| Settings::parse(&t)).unwrap_or_default();
        *self.settings.lock().unwrap() = settings;
        *self.saved.lock().unwrap() = settings;
        settings
    }

    pub fn settings(&self) -> Settings {
        *self.settings.lock().unwrap()
    }

    /// Changes them only in memory. [`Core::save`] writes them.
    pub fn set_settings(&self, settings: Settings) {
        *self.settings.lock().unwrap() = settings;
    }

    /// Writes the settings and the session, each one only if it changed. Calls may overlap: the last one
    /// to write has the last change.
    pub fn save(&self) -> Result<(), Error> {
        let settings = self.save_settings();
        self.save_session().and(settings)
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
    // Opening a pipe would wait forever.
    if !fs::metadata(file).is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = vec![];
    let file = File::open(file).ok()?;
    file.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn write_text(file: &Path, text: &str) -> Result<(), Error> {
    // The person may keep the file somewhere else, with a link here.
    let file = file.canonicalize().unwrap_or_else(|_| file.into());
    fs::create_dir_all(file.parent().ok_or(Error::NotFound)?)?;
    // Another file takes its place only when it is complete, so a crash never leaves half of it.
    let new = file.with_extension(format!("{}.tmp", std::process::id()));
    let done = fs::write(&new, text).and_then(|()| fs::rename(&new, &file));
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
        for (_, theme) in THEMES {
            for text_size in TEXT_SIZES {
                let settings = Settings { theme, text_size };
                save(&file, settings).unwrap();
                assert_eq!(load(&file), settings);
            }
        }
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
            let (link, real) = (dir.join("link.txt"), dir.join("real.txt"));
            fs::write(&real, "").unwrap();
            std::os::unix::fs::symlink(&real, &link).unwrap();
            let settings = Settings {
                theme: Theme::Dark,
                text_size: 16,
            };
            save(&link, settings).unwrap();
            assert!(link.is_symlink());
            assert_eq!(load(&real), settings);
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
