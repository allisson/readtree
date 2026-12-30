# Instructions for coding agents

Readtree is a code browser, where every file is read-only until the person allows its editing: a desktop app for macOS, Windows and Linux, in Rust with GPUI. `docs/spec.md` says what it must do and `docs/roadmap.md` says what comes next. Codes such as C5 or P1 are requirements in the spec. Read the parts about your change before you write code. If the code and the spec disagree, ask.

## Rules that never bend

The app never changes a project it opens, except a file that the person allowed, when they save it. Section 5 of the spec has the full list. In practice:

- `crates/core` has no function that writes, moves or deletes a file, runs a program or uses the network. It never runs `git`. There are three exceptions. `remote.rs` downloads the images of other sites that the person asked for, and nothing else uses the network. `settings.rs` writes only the app's own files (the settings, the session, the drafts with the text that was not saved, and what the terminal command leaves for the open app), and takes no path of a file to write from the interface. `edit.rs` writes in a file that is there, after `Core::allow` gave the permission for it, and no other code may. `crates/core/tests/boundary.rs` checks it.
- `crates/app` never touches the disk, the network or other programs. It asks the core, with a `ProjectId` and a `RelPath`, never an absolute path. `crates/app/tests/boundary.rs` fails on forbidden words, even in a comment or a text. Rename the word, do not loosen the test. The two exceptions are `picker.rs`, the folder picker of the system, and `outside.rs`, which opens a link after `web_address` of the core checks it.
- `crates/app/command` is the `readtree` command of the terminal, a separate executable. It starts only `readtree-app`, which is next to it, and no other code outside the tests starts a program.
- Everything that comes from a project is untrusted: file names, links, `.gitignore` and everything in `.git`. Check a path as text before any disk call, with `resolve` or `local` in `crates/core/src/path.rs`. On Windows, only looking up `//host/share` already connects to that computer.
- Check that something is a regular file before you open it. Opening a pipe waits forever.
- Do not open a repository with `gix`, because it follows paths written in `.git`. `crates/core/src/git.rs` reads only the files it needs.

## Code

- Slow work, such as reading the disk, runs outside the interface thread.
- Every text on the screen goes in `crates/app/src/text.rs`, in English and in Brazilian Portuguese. A component that keeps a text from when it was created needs the new one when the language changes, as in `use_language` of `search.rs`.
- Everything works from the keyboard, with visible focus.
- The colors come from the theme, in `crates/app/src/colors.json`. Do not fade a text with `opacity`. A new pair of text and background goes in the test of `colors.rs`.
- Look for a component in `gpui-kit` before you write one.
- `gpui` and `gpui-kit` have fixed versions. Update them only in a separate change. Ask before you add a dependency.
- A comment says why, not what. Mark a known limit with `shortcut: <the limit>, <when to fix it>`.
- `spikes` is throwaway code from phase 0. Do not change it or copy from it without review.

## Check your work

The same commands as `.github/workflows/ci.yml`:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
```

- `crates/app/tests/edit.rs` edits and saves files in the real window. A new way to take text from the screen must ask first, with `ask` of `crates/app/src/edit.rs`, and goes in that test.
- For a change in the core only, `cargo test -p readtree-core` is fast and opens no window.
- `crates/app/tests/session.rs` uses the real window from the keyboard, in about 40 seconds. It proves that nothing in the project changed and that nothing reached the network. Use a new feature there too.
- With `SESSION_PICTURE=/path/to/picture.png`, that test saves a picture of the window. Look at it after a visual change.
- A new way for a project to cause harm goes in `crates/core/tests/common/mod.rs`, the project full of traps that the tests share.
- A new Git case goes in `crates/core/tests/common/repos.rs`, with the changes that the reference command of the spec must list. The tests of the core and of the window open every one. A new way for a repository to run a program goes in `programs`, in the same file.
- What Git ignores is compared with the real `git` in `crates/core/tests/ignore.rs`. Tests may run `git`, the app may not.
- The window may be small in continuous integration. In a test, a row that is not on the screen cannot be found.
- The tests run on all three systems. Think of paths with `\`, CRLF line endings and file systems that ignore case.

## Changes

- Work in a branch, never in `main`. Pull requests are merged with squash.
- Write code, comments, documents and commit messages in plain English.
- When a change completes an item, mark it in `docs/roadmap.md`. When it settles a behavior, write it in `docs/spec.md`.
- Say what you did not check, such as a system you could not run.
