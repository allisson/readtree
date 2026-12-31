//! Runs the real app and controls its window, for the tests.

use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub const APP: &str = env!("CARGO_BIN_EXE_readtree-app");

/// The main key of the shortcuts.
pub const KEY: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

/// Goes back and forward (N2).
#[allow(dead_code)]
pub const BACK: &str = if cfg!(target_os = "macos") {
    "ctrl--"
} else {
    "alt-left"
};
#[allow(dead_code)]
pub const FORWARD: &str = if cfg!(target_os = "macos") {
    "ctrl-_"
} else {
    "alt-right"
};

/// The file of the settings in the folder of [`set_home`].
pub fn settings_file(home: &Path) -> PathBuf {
    home.join(if cfg!(target_os = "macos") {
        "Library/Application Support/readtree/settings.txt"
    } else {
        "readtree/settings.txt"
    })
}

/// The settings go to this folder, and not to the ones of who runs the test. The first time, they have the
/// language of the tests, because the one of the system may be another.
pub fn set_home(command: &mut Command, home: &Path) {
    let file = settings_file(home);
    if !file.exists() {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "language = en\n").unwrap();
    }
    for name in ["HOME", "XDG_CONFIG_HOME", "APPDATA"] {
        command.env(name, home);
    }
}

pub struct App {
    pub child: Child,
    pub stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

/// Only while a project is on the screen.
pub const PROJECT_MENU: &str = "role:button label:'Project menu'";

impl App {
    pub fn start(mut command: Command) -> Self {
        command.env("GPUI_KIT_DRIVER", "stdin");
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }
    pub fn ask(&mut self, line: &str) -> Value {
        writeln!(self.stdin, "{line}").unwrap();
        let mut reply = String::new();
        self.stdout.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap_or_else(|e| panic!("{line}: {e}: {reply:?}"))
    }
    #[track_caller]
    pub fn tell(&mut self, line: &str) -> Value {
        let reply = self.ask(line);
        assert_eq!(reply["ok"], true, "{line}: {reply}");
        reply
    }
    /// From the menu with the name of the project.
    #[allow(dead_code)]
    #[track_caller]
    pub fn close_project(&mut self) {
        self.tell(&format!("click {PROJECT_MENU}"));
        let close = "role:menuitem label:'Close project'";
        self.until(&format!("find {close}"), |e| !e.is_null());
        // It slides in.
        self.tell("wait 200");
        self.tell(&format!("click {close}"));
        self.until(&format!("find {close}"), Value::is_null);
    }

    /// Opens a file of the side panel in a tab to keep. With one click, the next file takes the tab.
    #[allow(dead_code)]
    #[track_caller]
    pub fn double_click(&mut self, target: &str) {
        for _ in 0..2 {
            self.tell(&format!("click {target}"));
        }
    }

    /// Asks again until the first element, or null without one, passes `check`, and returns it.
    #[track_caller]
    pub fn until(&mut self, line: &str, check: impl Fn(&Value) -> bool) -> Value {
        let mut reply = Value::Null;
        for _ in 0..100 {
            reply = self.tell(line);
            let first = reply["elements"].get(0).cloned().unwrap_or_default();
            if check(&first) {
                return first;
            }
            self.tell("wait 100");
        }
        panic!("{line}: {reply}");
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
