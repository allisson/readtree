# Phase 0: measurements

Measured on December 23 and 24, 2026. The prototypes are in `spikes/phase-0` and are meant to be thrown away. The maintainer chose GPUI on December 24. The other recommendations follow from the measurements.

## Summary

| Decision | Recommendation | Basis |
| --- | --- | --- |
| Git library | `gix`, with `git2` only to resolve `HEAD` in reftable repositories | Tested on macOS and Linux |
| Interface | GPUI and GPUI Kit, instead of Tauri | Tested on macOS, on a Windows 11 notebook, and in a Linux container without a GPU |
| Code display | The editor from GPUI Kit | Same |
| Diff display | The diff component from GPUI Kit, with the patch from the core | Same |
| Markdown display | The Markdown view from GPUI Kit, with SVG files cleaned by the core | Tested on macOS with 8 READMEs and a hostile file |
| Search library | `ignore` and `grep-searcher` | Tested on macOS, Linux and Windows |
| Watching the disk | `notify`, without read events | Tested on macOS, Linux and Windows |
| Network promise | Keep it, except for remote images in Markdown after a click (maintainer's choice, not in the prototype) | No webview, and no connection seen on macOS, Linux or Windows |
| Minimum versions | macOS 15, Windows 11, glibc 2.39 | Tested on macOS 15, Windows 11 and Ubuntu 24.04 |
| Name | Keep Readtree | No software trademark with this name found in the United States, Brazil or the European Union |

## Machines

- **Reference (proposed):** Apple M1, 8 cores, 16 GB, macOS 26.7.4.
- **Linux:** Debian 13 container (arm64, 4 cores, 8 GB) on the same machine, WebKitGTK 2.54.5, virtual display, no GPU. Good for behavior. Its times and memory do not represent a real Linux desktop.
- **Windows:** GitHub runner `windows-2025` (Windows Server, x64), no GPU. Good for behavior, not for speed.
- **Windows notebook:** Windows 11 Home, Intel Core Ultra 7 155H, 16 GB, integrated Intel Arc graphics, 2880x1800 at 120 Hz.
- **Not available:** a slower Windows PC, Windows 10, and Linux with NVIDIA.

Large repository: `rust-lang/rust` at `9431e4e320dee2ca9b1ddc393113a8d41d673ad5`, shallow clone, 65,717 tracked files, 204 MB in the searched files.

## Git: `gix` 0.91 and `git2` 0.22 (libgit2 2.0)

`fixtures.py` builds 20 small repositories for the cases in the spec, plus the hostile one. `check.py` compares each library with the reference command in those 20, in a subfolder of one of them and in a real LFS repository: 22 cases on macOS. For Windows, three more repositories (links with `core.symlinks` on, links kept as text files, and a path over 260 characters) and a second level of subfolder were added, and they pass on macOS too. The fixtures are synthetic: the real ones were the large repository and the LFS one, and the LFS one had pointers only.

| | `gix` | `git2` |
| --- | --- | --- |
| Cases that match Git 2.98 | 21 of 22 | 14 of 22 |
| Writes to the project or `.git` | None | None |
| Status, 65,717 files, macOS | 162 to 210 ms | 490 to 507 ms |
| Same, with every file's date changed | 2.1 s | 10.2 s |
| Status, Linux, warm | 96 to 109 ms | 213 to 222 ms |
| Programs run in the hostile repository | None, after removing the filters | None |
| SHA-256 | Yes | Yes |
| Reftable | Not references. Works with the workaround below | Yes |
| `working-tree-encoding` | Yes | No |
| Sparse index | Fails | Fails |
| Split index | Yes | Fails |
| Repository of another owner (Linux) | Opens | Opens, with owner validation off |

The `gix` column includes four pieces of code that the core must keep:

1. **Filters.** With its defaults, `gix` ran the `clean` and `process` programs of the hostile repository, and one broken filter made the whole status fail. Removing every `filter.*` section from the configuration in memory after opening stopped both. Files with an external filter then show as modified, so the core must read the `filter` attribute and show "Could not compare".
2. **CRLF.** Both libraries report a file as modified when only its size differs. The core must convert the file and compare its hash with the index.
3. **Reftable.** All the reftable pull requests upstream were closed without merging, except one that improves the error message ([#2970](https://github.com/GitoxideLabs/gitoxide/pull/2970)). The prototype resolves `HEAD` with `git2` and uses the low-level `gix` calls. This passed for reftable alone and with SHA-256, which are the planned defaults of Git 3.0. The core still needs its own submodule check for these repositories, because the one in `gix` also reads `HEAD`.
4. **Git LFS.** Without the filter, a downloaded file never matches its pointer, so even an untouched one can show as modified. The core reads the pointer in the index and compares the size and SHA-256 of the file, only when `.gitattributes` sends it to LFS. No LFS program runs. This must come before the normal comparison, which loads the whole file into memory.

### Downloaded Git LFS content

`lfs.py` compares the core, without `git-lfs` on its path, with Git 2.98 and `git-lfs` 3.8.1, on macOS. It uses a repository made for the test and a real one (`hf-internal-testing/tiny-random-bert`, 3 LFS files, the largest with 27 MB).

| Case | `gix` and the code above | `git2` alone |
| --- | --- | --- |
| Pointers only | Matches | Matches |
| Downloaded, not changed | Matches | Matches |
| Downloaded, only the dates changed | Matches | Shows every file as modified |
| Changed (same and other size), deleted, staged, new | Matches | Shows extra changes |
| 512 MB file, only the date changed | Matches, 0.64 s and 4 MB of memory | Shows it as modified, 1.1 s |

The index never changed. LFS extensions and pointers with an older version line were not tested.

`git2` would need workarounds for CRLF, sparse checkout, changes inside submodules, intent-to-add and `working-tree-encoding`, and has none for a split index.

Still open:

- **Sparse index:** neither library supports it. Changes should say the format is not supported.
- **Reference command:** Git 2.47, Apple Git 2.54 and Git for Windows 2.56.1 list CRLF-only files as modified, and Git 2.98 does not. The core follows Git 2.98, so a person with an older Git sees a file in `git status` that Readtree does not show. The tests must pin the Git version.

## Project search

Term `HashMap`, 4,839 matching lines, the same number as `rg`. Files over 5 MB and binary files skipped.

| | First result | Total |
| --- | --- | --- |
| `grep-searcher`, macOS, warm | 2.6 to 4.0 ms | 1.07 to 1.11 s |
| `memchr`, macOS, warm | 2.4 to 4.0 ms | 1.05 to 1.07 s |
| `grep-searcher`, macOS, new copy of the files | 2.8 to 6.8 ms | 1.10 to 1.15 s |
| `grep-searcher`, Linux, warm | 1.8 to 1.9 ms | 71 ms |

- The speed is the same, so `grep-searcher` wins: it already handles line numbers, binary files and encodings. Phase 1 used `regex` instead, on the files and the text that the core already reads (spec, section 7).
- Cancelling after 100 ms stopped the search at 110 ms.
- 14 tracked files match an ignore rule in this repository, so adding them back from the index matters.
- The "new copy" row is an approximation of a cold cache. A real one needs `sudo purge` or a restart.

## Watching the disk

| | macOS | Linux |
| --- | --- | --- |
| Time to start | 1 ms | 50 to 66 ms, for 4,955 folders |
| Delay of an event | About 16 ms | Not measured |
| Idle CPU over 4 s | No measurable use | Not measured |

- On Linux, `notify` also reports reads by default: 9,914 events with nothing changed. The app would react to its own searches. `EventKindMask::CORE` reduced it to the 3 real events.
- With a limit of 1,000 watches, it returns `MaxFilesWatch`, which the app can use to switch to updating on focus.

## Code and diffs in Tauri

Kept as the record of the alternative that was not chosen.

Times in ms, from the call to the second frame. The frame interval at 60 Hz is 16.7 ms.

| Case | Open, macOS | Open, Linux | Average frame while jumping through the file, macOS |
| --- | --- | --- | --- |
| 1 MB, colors | 59 | 291 to 302 | 18.5 |
| 5 MB, no colors | 23 | 31 to 35 | 16.7 |
| 5 MB, colors | 35 | 29 to 30 | 19.3 |
| 3 MB in one line, no colors | 32 | 28 to 35 | 16.7 (horizontal) |
| 3 MB in one line, colors | 23 | 29 to 30 | 19.5 (horizontal) |
| Diff of 5,000 lines, unified | 59 | 90 to 98 | 18.7 |
| Diff of 5,000 lines, side by side | 52 | 55 to 59 | 29.2 |

- Counting 22,222 matches in the 5 MB file took 166 to 174 ms on macOS.
- On Linux, no blank frame in 90 at wheel speed. After a jump to the middle, the text is there in the next frame and the colors take 0.3 to 0.6 s.
- On macOS (M1, 60 Hz, 6 runs), no blank frame in 90 at wheel speed either. After a jump, the text takes at most 1 ms more than the next frame, and the colors take 0.5 to 1.1 s in the 5 MB file and the diffs.
- Frame times on macOS at wheel speed (120 px per frame, 2 runs): 16.7 ms on average for files, with no frame over 25 ms except in the 3 MB line with wrapping (11 and 13 of 90, and 0 in a later run). The unified diff had 2 of 90. **The side by side diff had 17 and 18 of 90, the worst at 34 ms**, so it is the weak point.
- Limits of this check: the script moves the scroll position and looks at the page elements, not at the pixels on the screen. A real trackpad, which scrolls outside the page's thread, and a 120 Hz screen were not tested.
- No limit on line length was needed up to 3 MB. The first file opened on Linux includes the editor's warm-up, and was above the 150 ms target.
- **`override` is required:** the built-in diff gave up on this file and showed 1 change instead of 5,000.
- **Changes inside a line:** the core sent whole lines, so whole lines were highlighted. Highlighting words needs a second diff in the core.
- **Content policy:** Tauri adds a nonce to `style-src`, which disables `'unsafe-inline'` and blocks the CodeMirror styles. Passing the nonce through `EditorView.cspNonce` works and keeps the policy strict.

## GPUI instead of Tauri

A second viewer in `spikes/phase-0/gpui`, with `gpui` 0.3.0 and `gpui-kit` 1.1.0 (editor and diff components), measured on macOS (M1, 60 Hz) with the same texts, window size and steps. 2 to 3 runs each. "Late" is the number of frames over 25 ms.

| Measurement | Tauri + CodeMirror | GPUI |
| --- | --- | --- |
| Side by side diff of 5,000 changes, wheel speed, late of 90 | 17, 18, 18 | 0, 1, 1 |
| Unified diff, wheel speed, late of 90 | 1 to 2 | 0 |
| 5 MB with colors, wheel speed, late of 90 | 0 | 0 |
| 5 MB with colors, open | 24 to 35 ms | 53 to 83 ms |
| Diff, open | 43 to 66 ms | 33 to 45 ms |
| Colors after a jump, 5 MB file and diffs | 0.5 to 1.1 s | Next frame (17 to 20 ms). First colors 0.4 to 0.6 s after opening |
| 3 MB in one line, wrapped, resizing the window | 16.7 ms per frame | **About 1.2 s per frame: it freezes** |
| 3 MB in one line, colors | Yes | No, the editor turns colors off over 10,000 characters |
| Empty app: ready, footprint | 414 to 511 ms, 76 to 77 MB | 208 to 231 ms, 41 MB |
| Program size | 10 MB | 33 MB, not stripped |
| Internet connections | None | None |

- **The diff can stay in the core:** the component receives a finished patch. It also marks the changed word inside the line.
- **For about 0.3 s after a diff opens, the wheel is ignored** (19 of 90 events, in every run). The cause was not investigated.
- **GPUI limits a window without focus to 30 frames per second by default.** The spike turns that off.
- **It needs a recent Rust:** 1.97.1 does not compile it, 1.100.1 does.
- **How the two resize tests differ:** GPUI resized the window, the webview test narrowed the element that holds the editor.
- **By hand:** the maintainer scrolled the side by side diff on the MacBook, asked to use the trackpad, and found it smooth. In about 7 s of scrolling, 5 of 422 frames were late, the worst at 69 ms (cause not investigated).
- **Not tested:** a real Linux desktop, text selection.

### Markdown

The view from GPUI Kit, on macOS, with the first pages of the READMEs of bat, ripgrep, awesome, Oh My Zsh, public-apis, the-book-of-secret-knowledge, Tauri and VS Code, and with the hostile file in `spikes/phase-0/markdown`.

| Check | Result |
| --- | --- |
| Drawing | Headings, tables, nested lists, centered HTML, footnotes, colored code and local images are correct in the pictures |
| Scripts, styles, frames, videos | Not shown and not run |
| Remote images | Blocked. Every image went through our handler, which draws the address instead. No connection seen |
| Images by `../`, absolute path or `file:` | Blocked by our check of the real path |
| Links | All 13 clicks reached our handler with the real address. `javascript:`, `file:`, `data:` and `vscode:` were refused |
| Anchors | 201 of 201 found in the READMEs. The heading goes to the top, or as far as the end of the document allows |
| Shown and parsed | 65 to 165 ms for files up to 206 KB. 1.1 s for public-apis (437 KB, almost 3,000 table rows) |
| Wheel speed | 0 to 2 of 90 frames late |
| Resizing the window | 17 to 41 ms per frame on average up to 206 KB. 88 ms for public-apis, the worst at 217 ms |

What the core and the interface must add:

1. **SVG files can read outside the project.** An SVG in the project with `<image href="/path/file.png">` showed a picture from another folder, because GPUI follows the path. It is a project file, so checking its own path is not enough. The prototype rebuilds the SVG with `usvg` and refuses every file reference, which fixed it. This applies to every SVG the app shows. A path that names a server is worse on Windows, see below.
2. **Anchors are ours.** The view follows only footnotes. The prototype finds the heading in the source, and still needs repeated headings and emoji names.
3. **Relative links are ours.** The view only reports the address. Opening the file in a tab was not part of the prototype.

Differences from GitHub: `<details>` is always open, alerts such as `[!WARNING]` show as a plain quote, `:rocket:` stays as text, Mermaid and math show as source, and a numbered list inside a task item loses its numbers.

### GPUI on Linux

Debian 13 arm64 container without a GPU: Mesa draws on the CPU (`llvmpipe`). This shows that it works, not how fast it is on a real PC.

| Check | Result |
| --- | --- |
| Build | Works, 5 min 28 s with 3 jobs, no source changes |
| X11, Vulkan | Opens and draws correctly (screen capture checked) |
| Without Vulkan | Opens, with OpenGL (only the EGL and Gallium drivers were loaded). Its image was not checked |
| Wayland (weston) | Opens and draws correctly. It panics if the compositor has no `wl_seat`, as in weston's headless mode |
| Empty app | Ready in 367 to 403 ms the first time, then 102 to 110 ms. 135 MB (PSS), against 365 MB for Tauri in the same kind of container |
| Internet connections | None, every call traced with `strace` |
| 1 MB and 5 MB files | 16 ms per frame, 0 or 1 of 90 late. The first file of each run opened in 155 to 169 ms, the others in 55 to 66 ms |
| Diffs of 5,000 changes | 5 and 6 of 90 frames late on X11, 9 on Wayland (side by side) |
| 3 MB in one line, wrapped | **Did not finish in 75 s**, against about 45 s on macOS, where resizing froze |

### GPUI, Git, search and `notify` on Windows

[Run of December 24](https://github.com/allisson/readtree/actions/runs/51569154833) on the runner above, with no source changes. Windows draws on the CPU, so the frame times say nothing about a real PC.

| Check | Result |
| --- | --- |
| Build | Works, 6 min 55 s for GPUI and 3 min 3 s for the core |
| Drawing | Files and both diffs are correct in the pictures the app renders of itself. The screen was not captured |
| Empty app | Ready in 101 to 113 ms. 20 MB private, 45 MB working set |
| Internet connections | None in 10 s, sampled about twice a second, so a very short one could be missed |
| Files and diffs | Open in 27 to 71 ms. 8 to 20 of 90 frames late at wheel speed, though the app took at most 7 ms to prepare each one |
| 3 MB in one line, wrapped, resizing | **Freezes, up to 3.3 s per frame**, as on macOS |
| Status, 65,717 files | `gix` 383 to 449 ms, `git2` 422 to 444 ms. Both match `git status` for one changed and one new file, and leave the index unchanged |
| Search for `HashMap` | 4,839 lines, as on the other systems. First result in 3.6 to 5.5 ms, total 0.94 to 1.14 s |
| `notify` | Starts in under 1 ms. Reading 2,000 files caused no event. Creating and removing a file caused 4 |

### GPUI on a Windows notebook

The notebook above, with the package that `windows.ps1 package` builds. At 120 Hz the frame interval is 8.3 ms, but "late" still means over 25 ms.

| Check | Result |
| --- | --- |
| Scrolling by hand | The maintainer found it very smooth. None of 351 frames late, 8.3 to 8.6 ms on average, the worst at 20 ms |
| Wheel speed, files and both diffs | None of 90 late, 8.3 to 8.5 ms on average, the worst at 21 ms |
| Jumping through the file | 8 to 22 ms per frame on average. The unified diff is the slowest, with 2 of 60 late |
| Files and diffs, open | 21 to 92 ms |
| Resizing the window | **41 to 69 ms per frame, almost every one late**, even when the app prepares the frame in 1 to 2 ms. The cause is not known, see below |
| Empty app | Ready in 222 to 311 ms. 67 MB private, 84 MB working set. No connection in 10 s |
| Wheel right after opening a diff | Ignored for longer than on macOS: all 90 events in the unified diff, 54 of 90 side by side |
| Markdown | All 13 clicks correct and no late frames, but **22.6 s to open a 2 KB file** |

**The Markdown delay was a network access.** The runner took 22.3 s, almost the same on a very different machine, which points to a time limit and not to work. The hostile file has the image `//example.com/p.png`. The prototype looked up the real path of every address before refusing it, and on Windows that address is a file on another computer, so the system tries to connect to it. Opening a README could then contact a server chosen by its author, and Windows may offer the user's credentials to it. The system makes that connection, not the app, so watching only the app's connections does not show it. The prototype now refuses such addresses before touching the disk, and the same file opened in 1.9 s [on the runner](https://github.com/allisson/readtree/actions/runs/51584665363). That run is marked as failed because its limit was 1 s. The traffic itself was not captured: the evidence is the time.

**The other 1.9 s are probably the system fonts.** The first SVG of the project makes the prototype load all of them on the interface thread. On macOS, a small file took 317 ms with an SVG the first time and 101 ms the second, against 68 to 100 ms without one. The app must clean the SVG files outside the interface thread, and show the text first.

Closing the window while scrolling also crashed the prototype on Windows. It was an error in the measuring code, now fixed and checked on macOS.

**The small Git repositories pass on Windows.** On the runner, with Git for Windows 2.56.1, `gix` matches in 22 of 25 cases (23 repositories and 2 subfolders), and `git2` in 19. The 3 of `gix`:

- `crlf` and `crlf-system`: the file with only CRLF differences. It is the Git version, not Windows: Apple Git 2.54 gives the same answer on macOS. Against Git 2.98, `gix` is right.
- `sparse-index`: not supported, as on the other systems.

Symbolic links, links kept as text and paths over 260 characters match Git in both libraries. Nothing was written, and no program of the hostile repository ran, while Git itself ran three. `gix` with its defaults ran none there either, but it also returned no changes, so that is not proof that it is safe on Windows: the filters still have to be removed. LFS was not tested on Windows.

**The wheel ignored after opening a diff is a defect of GPUI Kit 1.1.0.** It also happens on macOS, for about 400 ms. In its first draw, the `Diff` list is only as wide as the text: 430 px side by side and 492 px unified, in a window of 1,200 px. The component then asks for another draw at the full width, but it asks while drawing, and GPUI drops that request. Until the colors are ready and cause a new draw, a wheel event to the right of the list reaches nothing. With the pointer on the left, no event was lost.

The prototype now asks for a redraw right after the first one: 90 of 90 wheel steps move the diff, in both modes, in 3 runs on macOS. Before, it was about 70. On the Windows runner, [90 of 90 steps](https://github.com/allisson/readtree/actions/runs/51592189935) were drawn in both modes, against 42 to 59 before. Not run again on the notebook. The app needs the same workaround until GPUI Kit fixes it.

**Slow resizing on the Windows notebook is a known limitation, accepted for now.** About 35 to 40 ms per frame are spent outside the preparation of the frame, whatever the content, so the cause is probably in GPUI or in Windows. The runner does not reproduce it: most files take 11 to 20 ms per frame there. The suspect is GPUI recreating the window buffers at every size (`ResizeBuffers`), but it was not confirmed: Windows blocked the measuring package on the notebook, and the maintainer chose to skip it. It only shows while the edge is dragged. To resume, commit `1b04d97` of the branch `spike/windows` times each step and has a possible fix to compare.

## Empty Tauri app

| | macOS | Linux (container) |
| --- | --- | --- |
| Start until the page is ready | 1,126 ms the first time, then 414 to 475 ms | 310 ms, then 186 to 192 ms |
| Memory, all processes | 76 MB (footprint) | 365 MB (PSS), drawing without a GPU and under `strace` |
| Internet connections | None in 11 s, sampled with `lsof` every 0.2 s | None in 10 s, every call traced with `strace` |

The 300 MB target needs a defined metric: footprint on macOS and PSS on Linux. Measure it on a real Linux desktop before keeping it.

**Windows, if Tauri is reconsidered:** Microsoft says WebView2 [collects required diagnostic data](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/data-privacy), and that the person controls the optional part in the Windows settings, not the app. `wry` already turns SmartScreen off. Proposed text for the spec: "Readtree makes no network calls. On Windows, the WebView2 component from Microsoft may send its own diagnostic data, according to the Windows settings."

## Minimum versions

| System | Minimum | Checked |
| --- | --- | --- |
| macOS | 15, arm64 and x64 | On 15.8.3, both |
| Windows | 11, x64 | On a Windows 11 notebook and on Windows Server 2022 |
| Linux | glibc 2.39 with X11 or Wayland, such as Ubuntu 24.04, x64 and arm64 | On Ubuntu 24.04, both, in X11 and Wayland |

On each GitHub machine, the prototype was built, read the status of this repository with `gix`, opened its window and drew the large diff with colors, checked in pictures. The first [run](https://github.com/allisson/readtree/actions/runs/51596972917) passed on macOS arm64 and Windows, and the second [run](https://github.com/allisson/readtree/actions/runs/51600974939) on the other three, after fixing the test script. These machines say nothing about speed, and Linux had no GPU and used a virtual screen.

- **Windows 10 is not supported** (maintainer's choice). It was not tested, because GitHub does not offer it. It may work, since Windows Server 2022 is only slightly newer, but nothing is promised.
- **The macOS programs declare a lower minimum than the real one:** 11.0 on arm64 and 10.12 on x64, the defaults of Rust. The app must declare 15.0, so that an older macOS refuses it with a clear message.
- **Linux needs glibc 2.39 because it was built on Ubuntu 24.04.** Building on an older system may lower it. Not tested.

## Name

- **Free:** Homebrew (formula and cask), winget, crates.io, npm and PyPI. The domains `readtree.dev`, `readtree.app` and `readtree.io` have no registration record.
- **Taken:** the GitHub account `readtree` (a user since 2021, no public repositories), `readtree.com` (since 2016) and `readtree.org` (since September 14, 2026). `readtree-app` is free on GitHub.
- **Other uses:** two reading apps for books, in Japan and Korea, and the `readTree` function in several libraries. Git also has a `git read-tree` command, which is unrelated and can write the index.
- **Trademarks, searched on December 24, 2026:**
  - USPTO (United States): one live READTREE, [serial number 97309592](https://tsdr.uspto.gov/#caseNumber=97309592&caseType=SERIAL_NO&searchType=statusSearch), in class 20 only: furniture and pet items. No READTREE for software. OXFORD READING TREE is live in class 9, for educational CD-ROMs.
  - INPI (Brazil): nothing for "readtree" or "read tree". The same search finds SOURCETREE and GITHUB.
  - EUIPO (European Union) and the other offices in [TMview](https://www.tmdn.org/tmview/#/tmview/results?page=1&pageSize=30&criteria=C&basicSearch=readtree): the same company has Readtree in class 20 in the European Union (018663699) and in the United Kingdom (UK00003760225). No READTREE for software in any office.
  - The closest names in class 9: OXFORD READING TREE, from Oxford University Press, live in the European Union, the United Kingdom, the United States and South Korea, for educational material, and BREADTREE, in China.
  - This is not legal clearance.
- **Decision:** the maintainer kept Readtree on December 24, 2026, with the repository at `allisson/readtree` and the site at `readtree.allisson.dev`, so no domain or GitHub organization is needed. The alternative was `rdtree`, but on Windows `rd` is the command that deletes folders.

## Still to do

- [x] Windows: GPUI, `notify` and connections, on a runner without a GPU.
- [x] A real Windows 11 PC, at 120 Hz.
- [x] Confirm on Windows that a Markdown file no longer waits for another computer.
- [x] The small Git repositories on Windows.
- Skipped: why resizing the window is slow on the Windows notebook. It is a known limitation.
- Left out, no hardware: Linux with an NVIDIA card, and memory on a real Linux desktop.
- [x] Why the wheel is ignored right after opening a large diff.
- [x] Minimum versions, on macOS 15, Ubuntu 24.04 and Windows Server 2022.
- [x] Trademark databases: USPTO, INPI and EUIPO.
- [x] Add the source of the interface prototype to the repository.

## Running it again

```sh
cd spikes/phase-0
(cd core && cargo build --release -j 4)
python3 fixtures.py /tmp/fixtures   # the folder must not exist
python3 check.py core/target/release/phase0-core /tmp/fixtures
python3 lfs.py core/target/release/phase0-core <folder with git-lfs> /tmp/lfs <repository URL>   # /tmp/lfs must not exist
core/target/release/phase0-core search grep <folder> <term>

cd viewer && npm install && npm run build
(cd src-tauri && cargo build --release --features custom-protocol -j 4)
MODE=bench src-tauri/target/release/phase0-viewer
python3 ../macos-app.py src-tauri/target/release/phase0-viewer 12

cd ../gpui && cargo build --release -j 4   # Rust 1.100.1
MODE=bench ONLY=diff target/release/phase0-gpui   # ONLY filters by name
DOCS=../markdown:README.md MODE=markdown target/release/phase0-gpui   # folder:file, separated by commas
# The SVG test needs a PNG at /tmp/readtree-outside.png, which must not appear
MODE=try target/release/phase0-gpui   # scroll the large diff by hand, late frames are printed
# With --features shots: MODE=shots SHOTS=<folder> times the colors and saves pictures
```

The viewer window stays on top, because macOS pauses the frames of a covered window and the measurement never ends.

On Linux, `Dockerfile` has the dependencies and `linux.sh` has the steps. On Windows, `windows.ps1` has the steps, and `.github/workflows/spike-windows.yml` runs it.
