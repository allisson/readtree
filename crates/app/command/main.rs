//! The `readtree` command. It checks the paths, starts the app that is next to it, and ends, so the
//! terminal is free. The app finds out if there is a window open already (docs/spec.md, P7).
//!
//! It is not part of the app because the app never starts a program, and because on Windows a graphical
//! app cannot answer to the terminal.

use readtree_core::split_line;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

fn main() -> ExitCode {
    let mut paths = vec![];
    let mut failed = false;
    for path in std::env::args_os().skip(1) {
        match check(Path::new(&path)) {
            Ok(path) => paths.push(path),
            Err(e) => {
                eprintln!("readtree: {}: {e}", Path::new(&path).display());
                failed = true;
            }
        }
    }
    if failed {
        return ExitCode::FAILURE;
    }
    if let Err(e) = start(&paths) {
        eprintln!("readtree: the app did not start: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn check(path: &Path) -> io::Result<PathBuf> {
    match path.metadata() {
        Ok(found) if found.is_dir() || found.is_file() => {}
        Ok(_) => return Err(io::Error::other("it is not a file or a folder")),
        // It may be a file and a line, which the app separates again (docs/spec.md, N1).
        Err(e) => {
            let file = path.to_str().and_then(split_line);
            match file.map(|(file, _)| Path::new(file).metadata()) {
                Some(Ok(found)) if found.is_file() => {}
                Some(Ok(_)) => return Err(io::Error::other("only a file can have a line")),
                _ => return Err(e),
            }
        }
    }
    // The app starts in another folder.
    std::path::absolute(path)
}

fn start(paths: &[PathBuf]) -> io::Result<()> {
    // The command may be a link in another folder.
    let command = std::env::current_exe()?.canonicalize()?;
    let app = command.with_file_name(format!("readtree-app{}", std::env::consts::EXE_SUFFIX));
    let mut app_command = Command::new(&app);
    app_command
        .args(paths)
        // In the folder of the terminal, the app would keep it busy on Windows.
        .current_dir(app.parent().unwrap_or(&app))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Closing the terminal, or Ctrl+C there, does not end the app.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut app_command, 0);
    // DETACHED_PROCESS and CREATE_NEW_PROCESS_GROUP.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut app_command, 0x8 | 0x200);
    let spawned = app_command.spawn();
    let named = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", app.display()));
    spawned.map(drop).map_err(named)
}
