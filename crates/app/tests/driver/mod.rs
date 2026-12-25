//! Runs the real app and controls its window, for the tests.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub const APP: &str = env!("CARGO_BIN_EXE_readtree-app");

/// The main key of the shortcuts.
pub const KEY: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

/// The settings go to this folder, and not to the ones of who runs the test.
pub fn set_home(command: &mut Command, home: &Path) {
    for name in ["HOME", "XDG_CONFIG_HOME", "APPDATA"] {
        command.env(name, home);
    }
}

pub struct App {
    pub child: Child,
    pub stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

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
