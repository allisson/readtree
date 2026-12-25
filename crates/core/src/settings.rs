//! The settings of the app, in a text file in the user's configuration folder (docs/spec.md, S2).
//!
//! This is the only code of the core that writes, and it writes nothing else. The interface gives the
//! values and never a path.

use crate::{Core, Error};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

/// The size of the code and the documents, in pixels.
pub const TEXT_SIZES: RangeInclusive<u8> = 13..=20;

/// The file has a few short lines. Anything after this is not read.
const MAX_BYTES: u64 = 64 * 1024;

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
        let settings = settings_file().map(|f| load(&f)).unwrap_or_default();
        *self.settings.lock().unwrap() = settings;
        *self.saved.lock().unwrap() = settings;
        settings
    }

    pub fn settings(&self) -> Settings {
        *self.settings.lock().unwrap()
    }

    /// Changes them only in memory. [`Core::save_settings`] writes them.
    pub fn set_settings(&self, settings: Settings) {
        *self.settings.lock().unwrap() = settings;
    }

    /// Writes the settings if they changed. Calls may overlap: the last one to write has the last change.
    pub fn save_settings(&self) -> Result<(), Error> {
        let mut saved = self.saved.lock().unwrap();
        let settings = self.settings();
        if *saved != settings {
            save(&settings_file().ok_or(Error::NotFound)?, settings)?;
            *saved = settings;
        }
        Ok(())
    }
}

/// `None` if the system does not say where the user's folder is.
fn settings_file() -> Option<PathBuf> {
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
    Some(config?.join("readtree/settings.txt"))
}

fn load(file: &Path) -> Settings {
    // Opening a pipe would wait forever.
    if !fs::metadata(file).is_ok_and(|m| m.is_file()) {
        return Settings::default();
    }
    let mut bytes = vec![];
    match File::open(file).and_then(|f| f.take(MAX_BYTES).read_to_end(&mut bytes)) {
        Ok(_) => Settings::parse(&String::from_utf8_lossy(&bytes)),
        Err(_) => Settings::default(),
    }
}

fn save(file: &Path, settings: Settings) -> Result<(), Error> {
    // The person may keep the file somewhere else, with a link here.
    let file = file.canonicalize().unwrap_or_else(|_| file.into());
    fs::create_dir_all(file.parent().ok_or(Error::NotFound)?)?;
    // Another file takes its place only when it is complete, so a crash never leaves half of it.
    let new = file.with_extension(format!("{}.tmp", std::process::id()));
    let done = fs::write(&new, settings.to_text()).and_then(|()| fs::rename(&new, &file));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    Ok(done?)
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
