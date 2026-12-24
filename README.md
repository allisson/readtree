# readtree

A read-only code browser: a desktop app to read code, documentation and Git changes. It never edits, runs or writes anything in the projects you open.

It is being built. Today it opens one folder, shows its tree and shows a file with colors. See the [specification](docs/spec.md) and the [roadmap](docs/roadmap.md).

## Run it

It needs Rust 1.100.1 or later. On Linux, also the packages listed in [ci.yml](.github/workflows/ci.yml).

```sh
cargo run --release -- path/to/folder
```

## Test it

```sh
cargo test --workspace --all-features
```

This opens a real window for about ten seconds, uses it from the keyboard, and checks that the project did not change and that the app made no connection. On Linux it needs `strace`. For the tests without a window, use `cargo test -p readtree-core`.

## Where things are

| Folder | What it has |
| --- | --- |
| `crates/core` | Everything that reads the disk. No interface, and no function that writes |
| `crates/app` | The interface, with GPUI. A test fails if it uses the disk, the network or other programs |
| `docs` | Specification, roadmap, measurements and prototype |
| `spikes` | Throwaway code from phase 0 |
