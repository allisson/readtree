# Contributing to Readtree

Readtree reads code and never changes it. One person maintains it, so a small and focused change is the easiest to accept.

## What is out of scope

These will be declined, even with the code ready:

- Editing code, or replacing text.
- A terminal, a debugger, builds, or running tasks or code.
- A language server.
- Plugins.
- Managing dependencies.
- Any Git command that writes, such as stage, commit, checkout or fetch.

A new feature has to directly help to browse code, read documentation or inspect changes. Some that do are already planned for before version 1.0, such as commit history, comparison of branches and blame. The full list is in [phase 6 of the roadmap](docs/roadmap.md#phase-6-history-and-a-wider-search-010-and-later).

## Report a problem

[Open an issue](https://github.com/allisson/readtree/issues) with:

- The system and its version, and the version of Readtree, which is in Settings, General.
- What you did, what you expected, and what happened.
- For a wrong list of changes, the output of `git status --porcelain=v2`.
- If you can, a small project that shows the problem. Remove what is private from it, and from the pictures.

**Did Readtree change a file of your project, run a program from it, or use the network without your click?** That breaks its [main promise](docs/spec.md#5-read-only-guarantee) and comes before anything else. If a project could use it to attack someone, do not write the details in the issue, because everyone can read it. Say only that you found a security problem, and we will agree on a private way to send them.

## Propose a change

- **A fix or a better text:** send the pull request.
- **A new feature, a new dependency or a change in how something works:** open an issue first, so you do not write code that will be declined.

## Make the change

1. Build the app, as in the [README](README.md#build-it).
2. Read the part of the [specification](docs/spec.md) about your change. If the code and the specification disagree, ask in an issue.
3. Read [AGENTS.md](AGENTS.md). It is written for coding agents, but its rules are the rules for everyone: what the app can never do, where texts and colors go, and where to add a test.
4. Work in a branch, and add a test that fails without your change.
5. Run the same checks as the continuous integration:

   ```sh
   cargo fmt --check
   cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
   cargo test --workspace --all-features --locked
   ```

   The last one opens real windows for a few minutes, so do not use the keyboard while it runs. For a change only in `crates/core`, `cargo test -p readtree-core` opens none.

Every text of the app is in English and in Brazilian Portuguese. If you do not speak one of them, repeat the text in the other language and say so in the pull request.

## Send the pull request

- One subject in each pull request, in plain English.
- Say why the change is needed, and what you did not check, such as a system you do not have.
- For a visual change, add a picture of before and after.
- The tests have to pass on macOS, Windows and Linux. Sometimes GitHub has no macOS machine free and cancels that job. That is not your fault, and it only has to run again.

Pull requests are merged with squash, under the [MIT license](LICENSE) of the project.
