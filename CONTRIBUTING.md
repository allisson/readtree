# Contributing to Readtree

Readtree reads code, and changes a file only when the person allows it and saves it. One person maintains it, so a small and focused change is the easiest to accept.

## What is out of scope

These will be declined, even with the code ready:

- Editing code, or replacing text.
- A terminal, a debugger, builds, or running tasks or code.
- A language server.
- Plugins.
- Managing dependencies.
- Any Git command that writes, such as stage, commit, checkout or fetch.

A new feature has to directly help to browse code, read documentation or inspect changes. What comes next is in [the roadmap](docs/roadmap.md).

## Report a problem

Look at the [known limits](README.md#limits) first.

[Fill in the form](https://github.com/allisson/readtree/issues/new?template=problem.yml). It asks for what is needed to find the problem. If you can, add a small project that shows it, without anything private.

**Did Readtree change a file that you did not save, lose text that you wrote, run a program from it, or use the network without your click?** That breaks its [main promise](docs/spec.md#5-read-only-guarantee) and comes before anything else. If a project could use it to attack someone, do not open an issue, because everyone can read it. [Report it in private](https://github.com/allisson/readtree/security/advisories/new).

## Propose a change

- **A fix or a better text:** send the pull request.
- **A new feature, a new dependency or a change in how something works:** open an issue first, so you do not write code that will be declined.

## Build it

It needs Rust 1.100.1 or later. On Linux, also the packages listed in [ci.yml](.github/workflows/ci.yml).

```sh
cargo build --release
target/release/readtree path/to/folder
```

`readtree` starts `readtree-app`, so the two executables have to stay in the same folder. `cargo run --release -- path/to/folder` runs the app itself, without the `readtree` command.

## Where things are

| Folder | What it has |
| --- | --- |
| `crates/core` | Everything that reads the disk. No interface, and it writes only the app's own files and the file that you allow |
| `crates/app` | The interface, with GPUI. A test fails if it uses the disk, the network or other programs. The terminal command is in `command` |
| `assets` | The icon |
| `packaging` | The scripts that make the installers and the pictures of the README, and the one that measures the app |
| `docs` | Specification, roadmap, measurements, prototype and the pictures of the README |
| `spikes` | Throwaway code from phase 0 |

## Make the change

1. [Build the app](#build-it).
2. Read the part of the [specification](docs/spec.md) about your change. If the code and the specification disagree, ask in an issue.
3. Read [AGENTS.md](AGENTS.md). It is written for coding agents, but its rules are the rules for everyone: what the app can never do, where texts and colors go, and where to add a test.
4. Work in a branch, and add a test that fails without your change.
5. Run the same checks as the continuous integration:

   ```sh
   cargo fmt --check
   cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
   cargo test --workspace --all-features --locked
   ```

   The last one opens real windows for a few minutes, so do not use the keyboard while it runs. For a change only in `crates/core`, `cargo test -p readtree-core` opens none. On Linux, the tests need `strace`.

Every text of the app is in English and in Brazilian Portuguese. If you do not speak one of them, repeat the text in the other language and say so in the pull request.

## Send the pull request

- One subject in each pull request, in plain English.
- Say why the change is needed, and what you did not check, such as a system you do not have.
- For a visual change, add a picture of before and after.
- The tests have to pass on macOS, Windows and Linux. Sometimes GitHub has no macOS machine free and cancels that job. That is not your fault, and it only has to run again.

Pull requests are merged with squash, under the [MIT license](LICENSE) of the project.

## Make the packages

Each script runs on its own system and leaves the result in `target/packages`:

- `packaging/macos.sh`, after `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.
- `packaging/windows.sh`, in Git Bash, with Inno Setup 6 and Python.
- `packaging/linux.sh`, on Ubuntu 24.04, with `rpm` and `dpkg-dev`.

## Release a version

1. Change `version` in `Cargo.toml`, run `cargo check` to update `Cargo.lock`, and merge it.
2. Push the tag `v<version>`. The `packages` workflow builds and tests everything, and leaves a draft release.
3. Review the draft and publish it. The addresses in the next steps work only after that.
4. Download `channels` from the run. `packaging/channels.sh` made it.
5. Copy `Casks/readtree.rb` to the `Casks` folder of the `allisson/homebrew-tap` repository.
6. Send the `winget` folder, which the workflow already checked with `winget validate`, to [winget-pkgs](https://github.com/microsoft/winget-pkgs), in `manifests/a/Allisson/Readtree/<version>`.
