# Readtree

A desktop app to read code, documentation and Git changes, in several projects at once. It never runs anything in the projects you open, and changes a file only when you allow it and save it.

It is made in Rust, with [GPUI](https://gpui.rs) and [GPUI Kit](https://gpui-kit.com) for the interface. Free and open source, for macOS, Windows and Linux.

<picture>
  <source srcset="docs/images/diff-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/diff-light.webp" alt="The Readtree window with the diff of a Rust file. The side panel lists two unstaged files and one staged file.">
</picture>

**Readtree is in beta.** [Install it](#install), and [report it](https://github.com/allisson/readtree/issues/new/choose) if something does not work.

- [What it does to your project](#what-it-does-to-your-project)
- [What you can do](#what-you-can-do)
- [Benchmarks](#benchmarks)
- [Install](#install)
- [Use it](#use-it)
- [Limits](#limits)
- [Development](#development)

## What it does to your project

Nothing, until you allow one file and save it:

- **It writes only in the file that you allow.** Every file opens locked. Ctrl+E lets you edit the one on the screen, for a small fix, and only Ctrl+S saves it. The app never creates, moves or deletes a file, and makes no commit. Its settings and session stay in a folder of its own.
- **It never runs its code.** Hooks, filters and other programs that a repository asks for do not run. Not even `git` does: the app reads the repository by itself.
- **It stays off the network.** No telemetry, no update check. Images from other sites in a document load only after you click.

Automated tests check this on the three systems: they use the app in a project full of traps, and compare every file and date before and after. When they save one file, no other may change. Section 5 of the [specification](docs/spec.md) has all the rules.

## What you can do

### Read the documents first

Markdown opens formatted, with tables, images and code. Links between documents open in the same project, and one click shows the source.

<picture>
  <source srcset="docs/images/reading-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/reading-light.webp" alt="The README of a project, formatted, with a code block and a table.">
</picture>

### Find it in the whole project

Results show as they are found, by file, with the line and its text. Search for a text or a regular expression, in one project or in every open one. Or go to a file by name. What Git ignores stays out.

<picture>
  <source srcset="docs/images/search-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/search-light.webp" alt="The results of a search with a regular expression that finds each function, and a file open at one of them.">
</picture>

### See what changed

The Changes panel lists what is staged, unstaged and in conflict, and opens each diff, unified or side by side. A renamed file is one change, with both names. The lines of a conflict are marked in the code. Everything follows the disk while you work in another tool.

<picture>
  <source srcset="docs/images/conflict-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/conflict-light.webp" alt="A Rust file in conflict after a merge, with the lines of the conflict marked.">
</picture>

### Go through the history

The History panel lists the commits of a branch, with the message, the files and the diff of each one. It finds a commit by its message, its author or its hash, however old it is. The button next to the path of a file shows only the commits that changed it, also from before it had that name. In a diff, the button next to View file opens the whole file as it was in that commit. It also compares two branches or tags: what one has that the other does not.

<picture>
  <source srcset="docs/images/history-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/history-light.webp" alt="The commits found with the word wave, the message and the files of one of them, and the diff of a Rust file in that commit.">
</picture>

### Know who wrote each line

Blame shows the author and the day of each run of lines, also from before the file was renamed. From a line, one click opens what its commit changed.

<picture>
  <source srcset="docs/images/blame-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/blame-light.webp" alt="A Rust file with the author and the day next to its lines, and the commit of the line with the cursor.">
</picture>

### Fix it on the spot

Ctrl+E allows the editing of the file on the screen, for a typo or one more line, and Ctrl+S saves it. If the file changes on the disk meanwhile, your text stays, and the app asks which version to keep. Closing a tab, a project or the app asks before it discards what you did not save.

**The project still cannot run anything.** Saving writes your text in that one file and starts no program: no formatter, no build and no `git`, so no hook either. A repository can also ask for programs in its configuration, such as `core.fsmonitor` or a `textconv` filter, which `git` runs on a plain status or diff. Readtree reads the repository by itself, so they never start, with a file allowed or not. And it refuses to write inside `.git`, where that configuration is.

<picture>
  <source srcset="docs/images/edit-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/edit-light.webp" alt="A Rust file while it is edited, with a new comment. The mark in its tab says that it was not saved, and the footer says Editing.">
</picture>

## Benchmarks

Measured in the real app, with the repository of the [Rust language](https://github.com/rust-lang/rust) open: 65,717 files, on an Apple M1 with 8 cores and 16 GB, in version 26.7 of macOS.

| What | Median | Worst |
| --- | --- | --- |
| Open the app, with no project | 0.21 s | 0.22 s |
| Open the app with the repository, and list its changes | 0.63 s | 0.64 s |
| First results of a search in all the files | 35 ms | 35 ms |
| Search all the files to the end | 1.8 s | 1.8 s |
| Memory with no project | 61 MB | 61 MB |
| Memory with the repository open, after two searches | 135 MB | 136 MB |

Five runs of version 0.10.0, on December 28, 2026, with other apps open and the files already in the disk cache of the system. The first time after the computer starts is slower. There is no index: each search reads the files again. With no project, 6 MB of the memory come from measuring: the app alone uses 55 MB. Windows and Linux were not measured.

To repeat it, on macOS, `packaging/bench.py` says how.

## Install

Download the package from the [latest release](https://github.com/allisson/readtree/releases/latest). The packages are not signed, so macOS and Windows warn you before the first run.

| System | Needs | How |
| --- | --- | --- |
| macOS | macOS 15 or later, Apple silicon or Intel | Unzip it, move Readtree to Applications and open it once. Then go to System Settings > Privacy & Security and choose **Open Anyway** |
| Windows | Windows 11, x64 | Run the installer. If SmartScreen shows a warning, choose **More info** and then **Run anyway** |
| Linux | glibc 2.39 or later, such as Ubuntu 24.04, x64 or arm64 | Install the `.deb` or the `.rpm` file |

On macOS, you can also install it with [Homebrew](https://brew.sh), which adds the `readtree` command to the terminal:

```sh
brew install --cask allisson/tap/readtree
```

macOS blocks it the first time in the same way. This command does the same as **Open Anyway**. It removes the mark that blocks an app that was downloaded and is not notarized:

```sh
/usr/bin/xattr -dr com.apple.quarantine /Applications/Readtree.app
```

### Build it

It needs Rust 1.100.1 or later. On Linux, also the packages listed in [ci.yml](.github/workflows/ci.yml).

```sh
cargo build --release
target/release/readtree path/to/folder
```

`readtree` starts `readtree-app`, so the two executables have to stay in the same folder.

## Use it

### From the terminal

```sh
readtree                  # opens the app
readtree .                # opens this folder
readtree api web          # opens two projects
readtree src/main.rs      # opens the file, in its project
readtree src/main.rs:42   # opens it at line 42
```

The terminal is free right after. If the app is already open, the folder goes to the same window. The installers of Windows and Linux add the command. The zip of macOS does not: there, it is `/Applications/Readtree.app/Contents/MacOS/readtree`.

### Shortcuts

On macOS, use Cmd in place of Ctrl, except to switch tabs and to go back and forward.

| Shortcut | Action |
| --- | --- |
| Ctrl+P | Go to file. `main.rs:42` goes to a line of it, and `:42` to a line of the file on the screen |
| Ctrl+F | Find in file |
| Ctrl+Shift+F | Search in project |
| Ctrl+O | Open project |
| Ctrl+1 to Ctrl+9 | Go to project |
| Ctrl+Tab, Ctrl+Shift+Tab | Next and previous tab |
| Alt+Left, Alt+Right | Go back to the place you left, and forward again. On macOS, Ctrl+- and Ctrl+Shift+- |
| Ctrl+W | Close tab |
| Ctrl+E | Allow the editing of the file, or lock it again |
| Ctrl+S | Save the file |
| Ctrl+Shift+C, Ctrl+Shift+L | Copy the path of the file, and with the line, such as `src/main.rs:42` |
| Ctrl+B | Show or hide the side panel |
| F7, Shift+F7 | Next and previous change in the diff |
| Ctrl+, | Settings |

### Settings

Every choice applies right away: the language (English or Brazilian Portuguese), the theme, the fonts and their size, how Markdown opens, and the format of the diff. They are kept in `readtree/settings.txt`, in this folder:

| System | Folder |
| --- | --- |
| macOS | `~/Library/Application Support` |
| Windows | `%APPDATA%` |
| Linux | `$XDG_CONFIG_HOME`, or `~/.config` |

## Limits

Editing beyond a small fix, a terminal, plugins, a language server and any Git command that writes are out of scope, on purpose. The limits below are known, so there is no need to report them. If one gets in your way, [say so](https://github.com/allisson/readtree/issues/new/choose): that is how the next one to fix is chosen.

**Files**

- Files over 5 MB open without colors, files over 50 MB ask first, and files over 500 MB do not open.
- Text has to be in UTF-8, or in UTF-16 with a byte order mark.
- A line over 10,000 bytes has no colors, and long lines do not wrap in a file that has one.

**Search**

- It stops at 2,000 results in each project, and skips files over 5 MB and what Git ignores.
- A regular expression looks at one line at a time, without backreferences or look-around.
- Find in file looks only for literal text. It does not work in a diff, and in a Markdown document it goes to the source.

**Markdown**

- A document over 1 MB, or with too many levels of quotes and lists, shows only its source. One close to 1 MB takes almost a second to open and about 370 MB of memory.
- A link to a heading inside a list or a quote does not find it.

**Git**

- A file that needs an external filter to be compared shows "Could not compare", because the app does not run programs. Git LFS works without its program.
- Nothing is downloaded. In a partial clone, what is missing stays missing, and branches from other computers are as the last `git fetch` left them.
- A file renamed outside Git shows as deleted and untracked until you stage it.
- When a diff on the screen changes, the lines that you expanded are collapsed again.
- There is no comparison of any two commits without a branch or a tag.
- Blame does not go to the version before a commit, and does not use `blame.ignoreRevsFile`.

**The app**

- Quitting from the Dock of macOS, or ending the session of the system, does not ask about text that you did not save, and loses it.
- Tabs with a diff or with a file as it was in a commit, and the branches or tags that you compare, do not come back when the app opens again.
- Only the project on the screen follows the disk. The others update when you go to them.
- It does not tell you when there is a new version.
- Shortcuts cannot be changed.
- Screen reader support is not guaranteed.
- It was not tested on a Mac with an Intel processor, nor on a real Linux desktop, such as GNOME or KDE. The automated tests on Linux use a virtual screen.

The [specification](docs/spec.md) has the rules behind each one, and the [rare cases](docs/spec.md#49-rare-cases).

## Development

The [specification](docs/spec.md) says what the app must do, and the [roadmap](docs/roadmap.md) says what comes next. To report a problem or send a change, read the [contribution guide](CONTRIBUTING.md).

`cargo run --release -- path/to/folder` runs the app itself, without the `readtree` command.

### Test it

```sh
cargo test --workspace --all-features
```

This opens real windows for a few minutes and uses them from the keyboard. On Linux it needs `strace`. For the tests without a window, use `cargo test -p readtree-core`.

### Make the packages

Each script runs on its own system and leaves the result in `target/packages`:

- `packaging/macos.sh`, after `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
- `packaging/windows.sh`, in Git Bash, with Inno Setup 6 and Python.
- `packaging/linux.sh`, on Ubuntu 24.04, with `rpm` and `dpkg-dev`.

### Release a version

1. Change `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge it.
2. Push the tag `v<version>`. The `packages` workflow builds and tests everything, and leaves a draft release.
3. Review the draft and publish it. The addresses in the next steps work only after that.
4. Download `channels` from the run. `packaging/channels.sh` made it.
5. Copy `Casks/readtree.rb` to the `Casks` folder of the `allisson/homebrew-tap` repository.
6. Send the `winget` folder, which the workflow already checked with `winget validate`, to [winget-pkgs](https://github.com/microsoft/winget-pkgs), in `manifests/a/Allisson/Readtree/<version>`.

### Where things are

| Folder | What it has |
| --- | --- |
| `crates/core` | Everything that reads the disk. No interface, and it writes only the app's own files and the file that you allow |
| `crates/app` | The interface, with GPUI. A test fails if it uses the disk, the network or other programs. The terminal command is in `command` |
| `assets` | The icon |
| `packaging` | The scripts that make the installers and the pictures of this page, and the one that measures the app |
| `docs` | Specification, roadmap, measurements, prototype and the pictures of this page |
| `spikes` | Throwaway code from phase 0 |

## License

[MIT](LICENSE). The project in the pictures is invented.
