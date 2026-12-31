# Readtree

Read code, documentation and Git changes, in several projects at once. Readtree is a small and fast desktop app that never runs anything in your projects, and changes a file only when you allow it and save it.

Free and open source, for macOS, Windows and Linux.

<picture>
  <source srcset="docs/images/diff-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/diff-light.webp" alt="The Readtree window with the diff of a Rust file. The side panel lists two unstaged files and one staged file.">
</picture>

**Readtree is in beta.** If something does not work, [tell us](https://github.com/allisson/readtree/issues/new/choose).

[Install](#install) · [Open it from the terminal](#open-it-from-the-terminal) · [What you can do](#what-you-can-do) · [Your project is safe](#your-project-is-safe) · [Shortcuts](#shortcuts) · [Limits](#limits)

## Install

On macOS, with [Homebrew](https://brew.sh):

```sh
brew install --cask allisson/tap/readtree
```

Or download the package of your system from the [latest release](https://github.com/allisson/readtree/releases/latest):

| System | Needs | How |
| --- | --- | --- |
| macOS | macOS 15 or later, Apple silicon or Intel | Unzip it and move Readtree to Applications |
| Windows | Windows 11, x64 | Run the installer |
| Linux | glibc 2.39 or later, such as Ubuntu 24.04, x64 or arm64 | Install the `.deb` or the `.rpm` file |

### The first time you open it

The packages are not signed, so macOS and Windows warn you once.

- **macOS**, also with Homebrew: open it once, then go to System Settings > Privacy & Security and choose **Open Anyway**.
- **Windows:** if SmartScreen shows a warning, choose **More info** and then **Run anyway**.

<details>
<summary>Do it from the terminal on macOS</summary>

This command does the same as **Open Anyway**. It removes the mark that blocks an app that was downloaded and is not notarized:

```sh
/usr/bin/xattr -dr com.apple.quarantine /Applications/Readtree.app
```

</details>

## Open it from the terminal

The `readtree` command opens a folder or a file from where you are:

```sh
readtree .                # open this folder
readtree src/main.rs      # open a file, in its project
readtree src/main.rs:42   # open it at line 42
readtree api web          # open two projects
readtree                  # open the app
```

The terminal is free right after. If Readtree is already open, everything goes to the same window. A line and a column, such as `src/main.rs:42:7`, also work, so you can paste a place from the message of a compiler.

Homebrew and the installers of Windows and Linux add the command. If you downloaded the zip of macOS, add it yourself:

```sh
sudo mkdir -p /usr/local/bin
sudo ln -s /Applications/Readtree.app/Contents/MacOS/readtree /usr/local/bin/readtree
```

You can also open the app as any other, and choose a folder with Ctrl+O, or Cmd+O on macOS.

## What you can do

### Read the documents first

Markdown opens formatted, with tables, images and code. Links between documents open in the same project, find works in the formatted text, and one click shows the source. The text uses the whole width of the window. The images of the project open too, and an SVG shows as its text or as an image.

<picture>
  <source srcset="docs/images/reading-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/reading-light.webp" alt="The README of a project, formatted, with a code block and a table.">
</picture>

### Find it in the whole project

Search for a text or a regular expression, in one project or in every open one, and only in some files if you want, such as `src .rs`. The results show as they are found. Or go to a file by its name, and to a function, a type or a heading of the file on the screen.

<picture>
  <source srcset="docs/images/search-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/search-light.webp" alt="The results of a search with a regular expression that finds each function, and a file open at one of them.">
</picture>

### See what changed

See what is staged, unstaged and in conflict, with each diff unified or side by side, and find something in it. One click hides what changed only in spaces. It follows the disk while you work in another tool.

<picture>
  <source srcset="docs/images/conflict-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/conflict-light.webp" alt="A Rust file in conflict after a merge, with the lines of the conflict marked.">
</picture>

### Go through the history

Find a commit by its message, its author or its hash, and see its files and diffs. Copy the hash with one click. Follow one file, also from before it had that name, or open it as it was in a commit. Compare any two branches, tags or commits.

<picture>
  <source srcset="docs/images/history-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/history-light.webp" alt="The commits found with the word wave, the message and the files of one of them, and the diff of a Rust file in that commit.">
</picture>

### Know who wrote each line

Blame shows the author and the day of each line. One click opens what the commit changed, and another one goes to the blame from before it. The commits that the repository asks to ignore, such as the ones that only format the code, are skipped.

<picture>
  <source srcset="docs/images/blame-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/blame-light.webp" alt="A Rust file with the author and the day next to its lines, and the commit of the line with the cursor.">
</picture>

### Fix it on the spot

Found a typo? Ctrl+E lets you edit the file on the screen, and Ctrl+S saves it. If the file changes on the disk meanwhile, your text stays, and the app asks which version to keep.

<picture>
  <source srcset="docs/images/edit-dark.webp" media="(prefers-color-scheme: dark)">
  <img src="docs/images/edit-light.webp" alt="A Rust file while it is edited, with a new comment. The mark in its tab says that it was not saved, and the footer says Editing.">
</picture>

## Your project is safe

Readtree is made to open projects that you do not trust:

- **It writes only in the file that you allow.** Every file opens locked. The app never creates, moves or deletes a file of a project, and makes no commit. What it has to keep, such as its settings, stays in a folder of its own.
- **It runs nothing.** A repository can ask for programs, such as hooks, filters or `core.fsmonitor`, and `git` runs some of them on a plain status or diff. Readtree does not use `git`: it reads the repository by itself, so they never start, not even when you save a file.
- **It stays off the network.** No telemetry and no update check. Images from other sites in a document load only after you click.

Automated tests check this on the three systems, in a project full of traps. Section 5 of the [specification](docs/spec.md#5-read-only-guarantee) has all the rules.

## Shortcuts

Everything works from the keyboard. On macOS, use Cmd in place of Ctrl, except to switch tabs and to go back and forward.

| Shortcut | Action |
| --- | --- |
| Ctrl+P | Go to file. `main.rs:42` goes to a line of it. In the file on the screen, `:42` goes to a line, and `@name` to a function, a type or a heading |
| Ctrl+F | Find in the file or in the diff on the screen |
| Ctrl+Shift+F | Search in project |
| Ctrl+Tab, Ctrl+Shift+Tab | Next and previous tab |
| Alt+Left, Alt+Right | Go back to the place you left, and forward again. On macOS, Ctrl+- and Ctrl+Shift+- |
| Ctrl+E | Allow the editing of the file, or lock it again |
| Ctrl+S | Save the file |

<details>
<summary>All the other shortcuts</summary>

| Shortcut | Action |
| --- | --- |
| Ctrl+O | Open project |
| Ctrl+1 to Ctrl+9 | Go to project, in the order of the sidebar. Drag a project there to move it, or use the menu with its name |
| Ctrl+W | Close tab |
| Ctrl+Shift+C, Ctrl+Shift+L | Copy the path of the file, and with the line, such as `src/main.rs:42` |
| Ctrl+B | Show or hide the side panel |
| F7, Shift+F7 | Next and previous change in the diff |
| Ctrl+, | Settings |

</details>

## Settings

Ctrl+, opens them: the language (English or Brazilian Portuguese), the theme, the fonts and their size, how Markdown opens, and the format of the diff. Every choice applies right away.

<details>
<summary>Where they are kept</summary>

In `readtree/settings.txt`, in this folder:

| System | Folder |
| --- | --- |
| macOS | `~/Library/Application Support` |
| Windows | `%APPDATA%` |
| Linux | `$XDG_CONFIG_HOME`, or `~/.config` |

</details>

## Limits

Readtree is for reading. Editing beyond a small fix, a terminal, plugins, a language server and any Git command that writes are out of scope, on purpose.

The most important limits today:

- A crash or a power cut loses the text that you did not save.
- Search skips files over 5 MB and what Git ignores, and stops at 2,000 results in each project.
- Text has to be in UTF-8, or in UTF-16 with a byte order mark.
- It does not tell you when there is a new version.
- Screen reader support is not guaranteed.

<details>
<summary>All the other known limits</summary>

**Files**

- Files over 5 MB open without colors, files over 50 MB ask first, and files over 500 MB do not open.
- Images over 20 MB or 40 million pixels do not open. There is no zoom, and a diff does not show images.
- A line over 10,000 bytes has no colors, and long lines do not wrap in a file that has one.

**Search**

- The words that choose the files are plain text, without `*` or a way to leave files out.
- A regular expression looks at one line at a time, without backreferences or look-around.
- In a diff, a document, or with a regular expression, find in file stops at 10,000 matches.
- The symbols of a file are only for C, C++, C#, Go, Java, JavaScript, TypeScript, PHP, Python, Ruby, Rust and Markdown. They are the names in the text, so what a macro creates may be missing.

**Markdown**

- A document over 1 MB, or with too many levels of quotes and lists, shows only its source. One close to 1 MB takes almost a second to open and about 370 MB of memory.
- A link to a heading inside a list or a quote does not find it.

**Git**

- A file that needs an external filter to be compared shows "Could not compare", because the app does not run programs. Git LFS works without its program.
- Nothing is downloaded. In a partial clone, what is missing stays missing, and branches from other computers are as the last `git fetch` left them.
- A file renamed outside Git shows as deleted and untracked until you stage it.
- When a diff on the screen changes, the lines that you expanded are collapsed again.

**The app**

- Tabs with a diff or with a file as it was in a commit, and the branches, tags or commits that you compare, do not come back when the app opens again.
- Only the project on the screen follows the disk. The others update when you go to them.
- Shortcuts cannot be changed.
- It was not tested on a Mac with an Intel processor, nor on a real Linux desktop, such as GNOME or KDE. The automated tests on Linux use a virtual screen.

The [specification](docs/spec.md) has the rules behind each one, and the [rare cases](docs/spec.md#49-rare-cases).

</details>

There is no need to report these. But if one gets in your way, [say so](https://github.com/allisson/readtree/issues/new/choose): that is how the next one to fix is chosen.

## Benchmarks

With the repository of the [Rust language](https://github.com/rust-lang/rust) open, which has 65,717 files, on an Apple M1:

- **0.72 s** to open the app and list the changes.
- **36 ms** to the first results of a search in all the files.
- **134 MB** of memory, after two searches.

[All the numbers](docs/benchmarks.md), and how they were measured.

## Contributing

To report a problem, build the app or send a change, read the [contribution guide](CONTRIBUTING.md). The [roadmap](docs/roadmap.md) says what comes next.

Readtree is made in Rust, with [GPUI](https://gpui.rs) and [GPUI Kit](https://gpui-kit.com) for the interface.

## License

[MIT](LICENSE). The project in the pictures is invented.
