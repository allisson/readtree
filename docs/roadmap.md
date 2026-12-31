# Readtree: roadmap

The codes in parentheses (P1, C4, G3) are the requirements in `spec.md`.

## How to read this

The plan is for one person working on an open source project. That is why there are no dates: each phase has a relative size and an exit condition. A phase only ends when its condition is met.

| Phase | Deliverable | Size | Version |
| --- | --- | --- | --- |
| 0 | Technical risks answered | Medium | No version |
| 1 | Read and search code in one project | Large | 0.1 |
| 2 | Several projects in the same window | Medium | 0.2 |
| 3 | Rendered documentation | Small | 0.3 |
| 4 | Git changes | Large | 0.4 |
| 5 | Public beta on all three systems | Medium | 0.9 |
| 6 | History, comparison, blame and a wider search | Large | 0.10 and later |
| 7 | Edit an allowed file | Medium | 0.11 |
| 8 | Go to a line, go back, copy a path, and more of the history of Git | Medium | 0.12 |
| 9 | Find in the reading view, blame from before a commit, and what was hard to find on the screen | Medium | 0.13 |
| 10 | Stable version | Small | 1.0 |

If time gets short, the beta can ship without session restore (P5), without the change marks in the code (C7) and without the extra settings, as long as language, font and theme stay. The read-only guarantee cannot be cut.

## Phase 0: prove what could go wrong

Throwaway prototypes, with no final interface.

- [x] Choose how to navigate between projects: sidebar.
- [x] Choose the name: Readtree.
- [x] Check the name in the USPTO, INPI and EUIPO trademark databases, domains, Homebrew, winget and GitHub. Readtree stays.
- [x] Choose where the project lives: the repository stays at `allisson/readtree`. The site planned for `readtree.allisson.dev` was dropped in phase 5.
- [x] Add the source of the prototype to the repository and link it from the spec.
- [x] Update the prototype where it differed from the spec.
- [x] Make the prototype viewable by contributors, with [pictures of every screen](prototype/README.md).
- [x] Choose the reference machine for the measurements and record it: Apple M1, 16 GB.
- [x] Decide whether project content search is part of v1: it is.
- [x] Compare `gix` and `git2` on a large real repository, on a real one with LFS (pointers only) and on test repositories, including SHA-256, reftable and `working-tree-encoding`: `gix`.
- [x] Run both libraries on a hostile repository: no program runs once the filters are removed.
- [x] Search a repository with about 50,000 files using the ripgrep libraries: `ignore` and `grep-searcher`.
- [x] Watch a repository with about 50,000 files using `notify` on macOS and Linux, including the watch limit.
- [x] Compare Tauri and GPUI with a 5 MB file, a 3 MB line and a diff of 5,000 lines, and measure the empty app: GPUI.
- [x] Open the GPUI prototype on Linux, in X11 and Wayland, in a container without a GPU.
- [x] Run the GPUI prototype on Windows, with `notify` and the connections. Done on a runner without a GPU.
- [x] Open the prototype on a real Windows 11 notebook without an NVIDIA card, at 120 Hz: smooth.
- [x] Confirm on Windows that a Markdown file no longer waits for another computer: from 22.3 s to 1.9 s.
- [x] Run the small Git repositories on Windows: `gix` matches Git in all but the sparse index, once the Git version is taken into account.
- [x] Render the READMEs of a few known projects with the Markdown view of GPUI Kit, with remote images blocked: it stays.
- [x] Scroll the large diff by hand on macOS: smooth.
- [x] Compare a file with downloaded LFS content: it matches Git, without running the LFS program.
- [x] Build and open the prototype on macOS 15 and Ubuntu 24.04, on x64 and arm64, and on Windows Server 2022.
- [x] Choose the minimum versions: macOS 15, Windows 11 and glibc 2.39. Windows 10 is not supported.

**Left out, because the maintainer has no such hardware:** a real Linux desktop with an NVIDIA card. It stays as a known risk, and the first public version asks for people to test it.

**Exit when:** the items above are done, the libraries are recorded in the spec and the measurements are in the repository.

**If it fails:** if GPUI does not work on Windows or on Linux with NVIDIA, go back to Tauri with CodeMirror, whose measurements are also in `phase-0.md`.

## Phase 1: read and search code (0.1)

Project search comes last because it depends on reading files and on opening them at the right line.

- [x] Create the repository with the MIT license and a README.
- [x] Set up continuous integration on all three systems.
- [x] Create the workspace with two crates, the core and the GPUI interface, with fixed versions of `gpui` and `gpui-kit`.
- [x] Make continuous integration fail if the interface crate uses `std::fs`, `std::process` or `std::net`.
- [x] Create the test that proves nothing changed in the project, including `.git`.
- [x] Create the test that proves the app makes no network calls on its own, including the ones Windows makes for it when a path names another computer (spec, section 5).
- [x] Validate every path in the core and apply the symbolic link rules, with tests that include a cycle (spec, sections 4.2 and 5).
- [x] Let only the core add projects, and accept only project identifiers and relative paths from the interface (spec, section 5).
- [x] Make each screen work from the keyboard, with visible focus and support for reduced motion, from the start and in every phase.
- [x] Open a folder and browse the tree (P1 with one project, C1), with or without Git (P3, reading only).
- [x] Show code with colors and line numbers (C2, C3).
- [x] Find in the file and go to a file by name (C4, C5).
- [x] Apply the Git ignore rules to the tree, reading the index so a tracked file never counts as ignored (C1).
- [x] Apply the same rules to go to file (C5).
- [x] Apply the same rules to the project search (C8).
- [x] Open a file with a very long line without freezing. Code never wraps until the settings can turn wrapping on.
- [x] Handle binary files, large files, encodings and read errors (C6).
- [x] Update the tree and the open file when the disk changes (C9). If the system refuses to watch the folder, say so and update when the window gets focus.
- [x] Search the whole project, with results by file and cancellation when the term changes (C8).
- [x] Open the result at the line, with the match highlighted (C8).
- [x] System, light and dark themes, text size and basic shortcuts (S4).
- [x] Save the settings in the user's configuration folder (S2).
- [x] Keep the interface text out of the code, to translate later (S3).

**Exit when:** you can use the app for a week to read a real project, project search and go to file stay within the targets, and the read-only test passes on all three systems.

## Phase 2: several projects (0.2)

- [x] Create the project sidebar. The number of changed files comes with Git, in phase 4, and the settings button with the settings screen.
- [x] Open, switch and close projects in the same window (P1, P2, P4).
- [x] Keep tabs, scroll position, expanded folders and search term per project (P2).
- [x] Go to a file in every open project (C5).
- [x] Restore the session and list recent projects (P5, P6).
- [x] Open folders from the terminal, reusing the open window (P7).
- [x] Limit disk watching to the active project.
- [x] Create the settings screen with the General and Appearance sections, including the installed version, line height, ligatures, the code font and the font not found notice (S1, S5, S6).
- [x] Add the Reading section, with line wrapping, line numbers and tab width, and the list of shortcuts. Wrapping stays off for files with very long lines, with a notice.

**Exit when:** with three projects and ten tabs, switching and memory stay within the targets.

## Phase 3: documentation (0.3)

The Markdown view comes from GPUI Kit (spec, section 9).

- [x] Render Markdown and switch to source (D1, D2).
- [x] Follow relative links and anchors, and show local images (D3, D4).
- [x] Add the document font (S5) and the way to open Markdown to the settings.
- [x] Never run embedded HTML, and open only `http`, `https` and `mailto` links outside the app.
- [x] Block remote images until the person clicks "Load images", and download them in the core with the limits of the spec.
- [x] Prove that opening a document makes no request, and that the click requests only the images of that document.
- [x] Remove file references from every SVG before showing it.
- [x] Test with malicious Markdown files: scripts, paths outside the project, SVG files that point outside, strange links, and blocks so deep that they would end the app.

**Exit when:** the READMEs of ten well-known projects are readable, and no malicious test runs code or reads outside the folder.

**Result:** met on macOS, in the dark theme, with the READMEs of bat, ripgrep, Oh My Zsh, public-apis, Tauri, VS Code, FastAPI, axios, Neovim and Redis, before and after "Load images". The text, tables, lists, code and images are readable. Of the two longest, public-apis and axios, only parts were read. These small differences from GitHub come from GPUI Kit and stay for now:

- A note such as `> [!NOTE]` shows as a quote that starts with the text `[!NOTE]`.
- A name of an emoji, such as `:wink:`, shows as text.
- A line break inside inline code breaks the line.
- After an image in a narrow table cell, a word can break in the middle.

## Phase 4: Git changes (0.4)

The riskiest phase. Get the list right first, then make the diff look good.

- [x] Recognize the repository and show the branch, including detached HEAD, subfolders and worktrees (G1, G2).
- [x] Create the Changes panel, with the explanation for folders without Git (P3).
- [x] Create test repositories for each case in the spec: conflict, rename, submodule, subfolder, worktree, permission and type change, CRLF (also set in the system configuration), LFS, external filters, `working-tree-encoding`, partial clone, sparse checkout, untracked repository inside the project, SHA-256, reftable, another owner, binary file, unsupported encoding and no commits. The one of another owner is only simulated: Git is told that the owner is another, because the tests cannot give a file to another person.
- [x] List changes in conflict, unstaged and staged (G3, G4). A click opens the diff, and a file in conflict opens as text.
- [x] Show the number of changed files on each project icon.
- [x] Open a file in conflict as text, with the notice and the conflict lines marked.
- [x] Show the unified diff, then the side-by-side one (G5).
- [x] Move between changes in the diff with F7 and Shift+F7.
- [x] Ask for confirmation before opening a diff over 5,000 changed lines or of a file over 50 MB, and show the message for files that cannot be shown as text.
- [x] Mark changed lines in the code (C7).
- [x] Add the diff format and the lines around each change to the settings.
- [x] Update the diff when the disk changes (G6), as the list does. Watch the `.git` of a worktree or of a subfolder too, which is outside the project.
- [x] Show the branch and the changes of a reftable repository. The core reads the tables itself. `git2` would open the repository and follow the paths in its configuration.
- [x] Extend the read-only test to every test repository, and add the test that proves no configured program runs.

**Exit when:** the list matches the reference command in the spec (G3) in every test repository, except for the differences the spec accepts, and `.git` is identical after use.

## Phase 5: public beta (0.9)

The decisions on signing, the Homebrew channel and the Linux package format are in the spec, section 7.

- [x] Design the icon. It is `assets/icon.svg`.
- [x] Build installers for macOS, Windows and Linux, with the terminal command available after installing. On macOS, the Homebrew cask will link it.
- [x] Apply the signing decision to the installers: none is signed for now.
- [x] Prepare the distribution: a version tag makes a draft release with every package, and the files for Homebrew and winget.
- [x] Publish version 0.9.0 in the releases of the repository.
- [x] Create the Homebrew tap.
- [x] Send the first version to winget ([pull request](https://github.com/microsoft/winget-pkgs/pull/519271)). It can be installed from there only after Microsoft accepts it.
- [x] Do a full review of keyboard use and contrast.
- [x] Complete English and Brazilian Portuguese and enable the language choice (S3).
- [x] Make `README.md` the documentation of the project, with measurements of the real app. It takes the place of the site.
- [x] Give the interface the look of the icon (docs/spec.md, section 8).
- [x] Write the [contribution guide](../CONTRIBUTING.md), with the list of what is out of scope.
- [x] Show a file in a temporary tab with one click, and keep the tab with two (docs/spec.md, P2).
- [x] Collect issues through the repository, with a form for problems and a private way to report a security problem.

**Exit when:** people outside the project have used the app on all three systems, and there is no open issue about data loss, security or crashes.

## Phase 6: history and a wider search (0.10)

Everything here comes before 1.0, in the suggested order. Each item first writes its behavior in the spec, and can be published on its own.

- [x] Show the commit history, with the diff of each commit (docs/spec.md, section 4.6).
- [x] Compare two branches (docs/spec.md, section 4.7).
- [x] Detect renamed files (docs/spec.md, section 4.4, G7).
- [x] Search with regular expressions and across every open project (docs/spec.md, section 4.2, C8).
- [x] Show blame by line (docs/spec.md, section 4.8).

**Exit when:** the five are published, and the tests of section 5 of the spec pass with them.

## Phase 7: edit an allowed file (0.11)

It comes before 1.0, so that no stable version promises to never write. The reasons are in [the decision](adr/0001-edit-only-an-allowed-file.md), and the behavior is in the spec, section 4.10.

- [x] Write the behavior in the spec.
- [x] Save a file in the core, with the checks of E4 and the bytes kept as in E2. Let the boundary test accept the write only there.
- [x] Allow and lock a file, edit it and save it from the keyboard (E1, E2).
- [x] Keep the text that was not saved when the disk changes, and ask before closing (E3).
- [x] Add to the session test the session that saves one file (docs/spec.md, section 5).
- [x] In the change that lets the person save, update what the app promises in `README.md`, `AGENTS.md` and `CONTRIBUTING.md`.

**Exit when:** E1 to E4 work on all three systems, and the tests of section 5 of the spec pass with them.

## Phase 8: navigation and history (0.12)

The behavior is in the spec: section 4.11 for the navigation, and sections 4.6 and 4.7 for the history.

- [x] Write the behavior in the spec.
- [x] Go to a line, from go to file and from the terminal (N1).
- [x] Go back and forward (N2).
- [x] Copy the path of a file, with or without the line (N3).
- [x] Add the three to the session test, and a name with a line break to the project full of traps.
- [x] Add them to `README.md` and to the list of shortcuts in the settings.
- [x] Write the behavior of the history in the spec.
- [x] Choose a tag in a comparison (B5).
- [x] Find a commit by its message, its author or its hash (H6).
- [x] Show the history of a file (H5).
- [x] Show a file as it was in a commit (H7).
- [x] Add a file renamed on only one side of a merge, and the tags, to the test repositories.
- [x] Add the four to the session test.
- [x] Measure H6 in a repository with 100,000 commits.
- [x] Measure H5 in a repository with 100,000 commits.
- [x] Update `README.md`, which said that some of them were missing.

**Exit when:** N1 to N3, H5 to H7 and B5 work on all three systems, and the tests of section 5 of the spec pass with them.

## Phase 9: known limits and what was hard to find (0.13)

It removes limits that the README lists, and shows on the screen what only had a shortcut. The behavior is in the spec: section 4.3 for the reading view, 4.6 and 4.8 for the history and the blame, 4.10 for the drafts, 4.11 for the navigation, and 8 for the screen without a file and the buttons.

- [x] Write the behavior in the spec.
- [x] Add the buttons to go back and forward (N4).
- [x] Copy the path with a click in it (N3).
- [x] Keep the selected commit on the screen when its message opens.
- [x] Show what to do when no file is open.
- [x] Show the names of the History and View version buttons when there is room.
- [x] Mark the Blame button better while it is on, and add its border to the test of `colors.rs`.
- [x] Find in the reading view (D5).
- [x] Show the blame from before a commit (L4).
- [x] Find out how Git chooses the line before an ignored commit, and only then skip those commits (L5).
- [x] Keep the text when the app has to close without asking (E5), and change the rule of `AGENTS.md` about what the core writes.
- [x] Test a `blame.ignoreRevsFile` that leaves the repository, and one that is a pipe.
- [x] Add a draft that names a file outside its project to the tests.
- [x] Add the new features to the session test.
- [x] Update `README.md`, which lists some of them as limits, and its pictures.

**Exit when:** D5, L4, L5, E5 and N4 work on all three systems, or were removed from the spec on purpose, and the tests of section 5 of the spec pass with them.

## Phase 10: inside a file and a diff (0.14)

It finds the way inside what is on the screen, and changes two things about the window. The behavior is in the spec: section 4.1 for the order of the projects, 4.2 for the regular expression in find in file, 4.3 for the reading view, 4.4 for finding in a diff, 4.7 for the comparison, and 4.11 for the symbols. The suggested order is the one below, and the comparison is the first to leave if the phase grows.

- [x] Write the behavior in the spec.
- [x] Use the whole width in the reading view (D1).
- [x] Change the order of the projects (P8).
- [x] Decide if `tree-sitter`, which GPUI Kit already brings, becomes a direct dependency: it does.
- [x] Go to a symbol of the file (N5).
- [x] Find in a diff (G8).
- [x] Use a regular expression in find in file (C10).
- [x] Compare any two commits (B6).
- [x] Add the new features to the session test, except P8, which needs more than one project and has a test of its own.
- [x] Measure a document close to 1 MB again, now that its lines are wider.
- [x] Update `README.md`, which lists some of them as limits, and its pictures.

**Exit when:** P8, C10, G8, B6 and N5 work on all three systems, or were removed from the spec on purpose, and the tests of section 5 of the spec pass with them.

## Phase 11: what is on the screen and what is noise (0.15)

It shows where the open file is and what an image looks like, and leaves out of a search and of a diff what does not matter. The behavior is in the spec: section 4.2 for the search and the images, 4.4 for the diff, 4.6 for the hash, and 4.11 for the tree. The suggested order is the one below. Ignoring spaces is the first to leave if the phase grows, because it has to match Git.

- [x] Write the behavior in the spec.
- [ ] Copy the hash of a commit (H8).
- [ ] Show the file on the screen in the tree (N6).
- [ ] Search only in some files (C11).
- [ ] Show an image of the project (C12).
- [ ] Ignore spaces in a diff (G9), with cases in the test repositories where only spaces changed, compared with `git diff -w`.
- [ ] Add to the project full of traps an image that is damaged, one over the limits and an SVG that asks for other files, if they are not there yet, and open them in a tab.
- [ ] Add the new features to the session test.
- [ ] Measure again the first results and the full search, with and without words for the files.
- [ ] Update `README.md` and its pictures.

**Exit when:** N6, C11, C12, G9 and H8 work on all three systems, or were removed from the spec on purpose, and the tests of section 5 of the spec pass with them.

## Phase 12: stable version (1.0)

- [ ] Fix what the beta revealed.
- [ ] Measure everything against the targets again and publish the results.
- [x] Document known limits.

**Exit when:** every v1 requirement is done or was removed from the spec on purpose.

## Risks to watch

| Risk | Signal | Response |
| --- | --- | --- |
| Differences between systems | A bug that only shows up on one system | Test on all three from phase 1, not only in the beta |
| GPUI or GPUI Kit breaks or stops | An update that needs large changes, or no releases | Stay on the fixed version, then use a fork |
| Git more complex than expected | A list that differs from `git status` | Reduce the supported cases and say so in the interface, never show wrong data |
| Slow search in a large repository | First results above the target | Adjust limits and skipped files before considering an index |
| Growing scope | Requests for a terminal, plugins, or editing beyond section 4.10 of the spec | Decline based on section 10 of the spec |
| Losing the text of the person | Any report of a file damaged or text lost while editing | Fix it before anything else, and hold the release |
| A single maintainer | Issues piling up | Small phases and usable versions at every step |

## Next step

Phases 1 to 4 are built. What is left of phases 1 and 2 is to use the app for a week to read a real project, and fix what that shows. Phase 5 waits for winget to accept the app, and for people outside the project to use it on the three systems. Phase 6 is done: version 0.10.0 has all of it. Phase 7 is done too, and version 0.11.0 has it. Phase 8 is done too, and version 0.12.0 has it. Phase 9 is done too, and version 0.13.0 has it. Phase 10 is done too, and version 0.14.0 has it. Phase 11 is next, for version 0.15.0: its behavior is in the spec, and nothing is built yet. Phase 12 started with the known limits, which are in the README. The rest of it depends on what the beta reveals.
