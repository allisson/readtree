# readtree

A read-only code browser: a desktop app to read code, documentation and Git changes. It never edits, runs or writes anything in the projects you open.

It is being built. Today it opens several folders, shows their trees, shows files with colors, and searches them. See the [specification](docs/spec.md) and the [roadmap](docs/roadmap.md).

## Run it

It needs Rust 1.100.1 or later. On Linux, also the packages listed in [ci.yml](.github/workflows/ci.yml).

```sh
cargo run --release -- path/to/folder
```

This runs the app itself. For the `readtree` command, which gives the terminal back, use `cargo build --release` and then `target/release/readtree path/to/folder`. The two executables have to stay in the same folder.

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
6. Check the `winget` folder on Windows with `winget validate`, and send it to [winget-pkgs](https://github.com/microsoft/winget-pkgs), in `manifests/a/Allisson/Readtree/<version>`.

## The site

`site` is `readtree.allisson.dev`: plain HTML and CSS, with nothing to build. `index.html` and `pt-br/index.html` say the same in the two languages, so change them together. `packaging/site.py` takes the pictures again from the real app, on macOS.

Cloudflare Pages publishes it, with the Git integration: every push to `main` goes live, and every pull request gets a preview.

| Setting | Value |
| --- | --- |
| Build command | Empty |
| Build output directory | `site` |
| Custom domain | `readtree.allisson.dev` |

## Test it

```sh
cargo test --workspace --all-features
```

This opens a real window for about ten seconds, uses it from the keyboard, and checks that the project did not change and that the app made no connection. On Linux it needs `strace`. For the tests without a window, use `cargo test -p readtree-core`.

## Where things are

| Folder | What it has |
| --- | --- |
| `crates/core` | Everything that reads the disk. No interface, and it writes only the app's own files |
| `crates/app` | The interface, with GPUI. A test fails if it uses the disk, the network or other programs. The terminal command is in `command` |
| `assets` | The icon |
| `packaging` | The scripts that make the installers and the pictures of the site |
| `site` | The site |
| `docs` | Specification, roadmap, measurements and prototype |
| `spikes` | Throwaway code from phase 0 |
