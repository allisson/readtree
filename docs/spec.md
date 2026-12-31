# Readtree: specification

## 1. Summary

Readtree is a code browser, read-only by default: a desktop app for reading code, documentation and Git changes across several projects at once. It never runs anything in the projects you open, and writes only in a file that you allowed, when you save it (section 4.10).

**Principle:** read code, understand changes, fix a detail on the way, nothing else.

**Audience:** developers who need to inspect projects without opening a full editor. The project is open source and maintained by one person.

In this document, **[Handoff]** marks what came from the original document, **[Decided]** what was chosen later, and **[Proposed]** what can still change without breaking an agreement.

## 2. Decisions

| Topic | Decision | Source |
| --- | --- | --- |
| Name | Readtree, with `readtree` as the terminal command. No conflict in software was found, see `docs/phase-0.md` | Decided |
| Platforms | macOS, Windows and Linux | Handoff |
| Minimum versions | macOS 15 (arm64, x64), Windows 11 (x64), Linux with glibc 2.39 and X11 or Wayland, such as Ubuntu 24.04 (x64, arm64) | Decided |
| Stack | Rust, with GPUI and GPUI Kit for the interface. Chosen over Tauri and Svelte in phase 0, on December 24, 2026, for scrolling, startup and memory | Decided |
| Git scope in v1 | Local changes (staged, unstaged and untracked), commit history, comparison of branches and blame | Decided |
| Repository and documentation | `github.com/allisson/readtree`, and its `README.md` is the documentation. No site, domain or GitHub organization of its own | Decided |
| Settings | A dedicated screen with language, fonts and theme (system, light or dark) | Decided |
| Fonts | None ship with the app: it uses the system fonts or the ones the person types in | Decided |
| Model | Open source, MIT license, one maintainer | Decided |
| Terminal | A command to open folders, included in v1 | Decided |
| Network | The installed app makes no network access on its own and does not check for updates. The only exception is loading the remote images of a Markdown document, after a click | Decided |
| Switching projects | A sidebar with one icon per project | Decided |
| Content search | In the open file and across the whole project, included in v1 | Decided |
| Editing | Every file opens locked. The person can allow the editing of one file, in its tab, and save it. Before 1.0, see section 4.10 | Decided |

Decided on December 27, 2026: commit history, comparison of branches, blame, detection of renamed files, and search with regular expressions and across every open project come before 1.0, in phase 6 of the roadmap. The commit history is in section 4.6, the comparison of branches in section 4.7, the renamed files in section 4.4 (G7), the wider search in section 4.2 (C8), and blame in section 4.8.

Decided on December 29, 2026: going to a line, going back and forward, and copying the path of a file come before 1.0, in phase 8 of the roadmap. They are in section 4.11.

Decided on December 29, 2026: the history of a file, finding a commit, a file as it was in a commit and the tags in a comparison come in the same phase. They are H5 to H7, in section 4.6, and B5, in section 4.7.

## 3. Concepts

- **Project:** a folder opened by the user, with or without Git.
- **Project context:** open tabs, active tab, expanded folders, scroll position, selected panel (Files, Changes, Search or History) and search term. Each project has its own.
- **File tab:** shows the current content on disk, or the text that was not saved yet in an allowed file.
- **Editing permission:** what the person gives to one file, in its tab, so that it can be edited and saved. A file with it is **allowed**, and any other is **locked**. It is not the permission that the system gives to read or write a file.
- **Changes tab:** shows the diff of one file. The staged and unstaged diffs of the same file, the one of each commit and the one of each comparison are separate tabs.

## 4. Functional requirements

### 4.1 Projects

| ID | Requirement | Done when |
| --- | --- | --- |
| P1 | Open one or more folders in the same window | Three projects stay open and reachable without reopening any of them |
| P2 | Switch projects with one click or a shortcut | The project comes back with the same tab, scroll position and expanded folders |
| P3 | Accept folders without Git | Reading works, and the Changes panel explains why it is empty |
| P4 | Close a project | The others do not change, and the folder on disk is not touched |
| P5 | Restore the session when the app opens | Projects and tabs come back. A missing folder shows as unavailable without blocking startup |
| P6 | List recent projects | A project can be reopened without going through the folder picker |
| P7 | Open folders from the terminal | `readtree .` opens the current folder, and the terminal is free right after |
| P8 | Change the order of the projects | A project moves up or down in the sidebar, with the mouse and from the keyboard, and the order is the same after reopening the app |

P5 and P6 are **[Proposed]**, and P7 was decided later. The others come from the handoff.

Rules for several projects (P1, P2, P4) **[Proposed]**:

- A project comes back with the keyboard where it was, and reads again what changed on the disk meanwhile.
- Each project remembers whether its side panel is hidden. The width of the panel is the same for all.
- Opening a folder that is already open goes to its project.
- Closing a project shows the next one in the sidebar, or the previous one when it was the last. There is no confirmation, because nothing is lost on the disk, except when an allowed file has text that was not saved (E3).
- A folder that does not open shows why, and the open projects stay in the sidebar.

Rules for the order of the projects (P8) **[Proposed]**, decided on December 31, 2026, for phase 10 of the roadmap:

- Dragging the icon of a project in the sidebar moves it, and a line shows where it will go. A click without dragging still goes to the project.
- The menu of the project name, in the top bar, has Move up and Move down, which also work from the keyboard. Each one is disabled when the project is already at that end.
- The project on the screen stays the same, also when another one moves. Every project keeps its color, its tabs and its context.
- Ctrl+1 to Ctrl+9, go to file and the search in every open project follow the new order. Results of a search that are already on the screen keep theirs until the next search.
- The order is saved with the session (P5). Nothing changes on the disk of the projects.

Rules for file tabs (P2) **[Proposed]**:

- One click on a file of the side panel (Files, Changes, Search or History) shows it in a temporary tab, with its name in italics. The next file takes its place, so a project has one temporary tab at most.
- Two clicks keep the tab, on the file or on the tab. From the keyboard, it is Enter again on the same file, or on the same result of the search. In both cases the keyboard stays in the side panel.
- What the person asks for by name opens in a tab to keep: go to file, the terminal, a link in a document, View file and View changes.
- A new tab comes after the last one. A file that is already open goes to its tab.
- Each tab keeps its scroll position, its cursor and its search in the file. All the tabs of the project on the screen follow the disk (C9).
- Two open files with the same name also show the name of their folder. The full path shows on hover, and above the file.
- Closing a tab shows the next one, or the previous one when it was the last.
- Ctrl+Tab goes around at the end and takes the keyboard to the file. Closing a tab leaves the keyboard in the side panel if it was there.
- When the tabs do not fit, the row scrolls to the current one.

Rules for the session and the recent projects (P5, P6) **[Proposed]**:

- The projects come back in the same order, each one with its tabs, and the one that was on the screen shows. The temporary tab is still temporary. A file is read only when its tab comes to the screen.
- The place in each file, the open folders of the tree, except the ones of the file on the screen (N6), the searches and the width of the panel do not come back.
- Folders given in the terminal open after the ones of the session, and the last one shows.
- The app looks for the folders after the window opens, so a slow disk does not delay it. A project without its folder keeps its place and its tabs, with a mark in the sidebar. It offers to try again or to remove it from the sidebar, and going to it also tries again.
- The recent projects are the last ten that were closed, the last one first. An open project is not there.
- Without an open project, the recent ones show on the screen. Ctrl+O and the open project button list them after the folder picker, and go straight to the picker when there are none.
- The session is a text file, `session.txt`, next to the settings. The app writes it after each change. A path with a line break, or that is not valid text, is left out.

Rules for the command (P7):

- It accepts one or more folders. With no argument, it only opens the app.
- If the app is already open, the folder is added to the same window. If the project is already open, the app just goes to it.
- If it receives a file, it opens the project and the file. The project is the Git repository that contains the file or, without Git, the file's folder. A symbolic link opens the file it leads to. **[Proposed]**
- A path that does not exist prints an error in the terminal and returns a non-zero exit code. Then nothing opens, not even the other paths.
- The command is a small executable of its own, `readtree`, on the three systems. It checks the paths, starts `readtree-app`, which is next to it, and ends. On Windows, a graphical app does not reliably return output and an exit code to the terminal.
- Only one app is open for each user. It holds a lock on `open.lock`, next to the settings. Another one that starts, from the terminal or not, leaves its paths in a file there and ends when the first one takes it. After 10 seconds without an answer, it opens its own window.
- With or without paths, the open window comes to the front and closes any dialog. On Wayland, the system may only mark it as asking for attention.

### 4.2 Files and code

| ID | Requirement | Done when |
| --- | --- | --- |
| C1 | Browse the file tree | Folders load when expanded, without reading the whole project first |
| C2 | Show code with syntax highlighting | The languages in the initial list are recognized. Others show as plain text |
| C3 | Show line numbers | Numbers are not included when selecting or copying |
| C4 | Find in the open file | Shows the total, highlights the matches and moves to the next and previous one |
| C5 | Go to a file by name | Searches every open project, with the current project's files first |
| C6 | Handle special files | Binary files, files without permission and unsupported encodings each have their own message |
| C7 | Mark changed lines in the code | The mark shows next to the number, and the View changes button opens the diff |
| C8 | Search content across the whole project, or every open one | Lists results by file, with line number and excerpt. A click opens the file at that line, with the match highlighted |
| C9 | Update the tree and the open file when the disk changes | Works with or without Git and keeps the scroll position. The cursor stays in the same line and column. A file that was deleted, or that cannot be read anymore, keeps its tab, with the last content read and a notice. Text that was not saved stays (E3) |
| C10 | Use a regular expression in find in file | The option of C8 is next to the text to find, and finds the same matches in the file |
| C11 | Search only in some files | With `crates .rs` in the field of the files, every result of C8 is in a file whose path has both words |
| C12 | Show an image of the project | A PNG, JPEG, GIF or WebP file opens as an image, and an SVG shows as its text or as an image |

- **Initial languages [Proposed]:** JavaScript, TypeScript, Python, Rust, Go, Java, C, C++, C#, PHP, Ruby, HTML, CSS, SQL, Shell, JSON, YAML, TOML and Markdown. GPUI Kit stops after 20 ms on a language inside another. So in a Markdown file over about 20 KB, headings keep their colors, but bold, links and code inside a paragraph may show plain. The same can happen with a very large script inside HTML.
- **Encodings [Proposed]:** UTF-8, and UTF-16 with a byte order mark. Anything else counts as unsupported in v1.
- **Ignored files [Proposed]:** anything Git ignores shows dimmed in the tree and is left out of C5 and C8. The rules come from `.gitignore`, `.git/info/exclude` and the global Git ignore file. `.ignore` and `.rgignore` files have no effect. A tracked file never counts as ignored, even if it matches a rule, so the core also reads the Git index. A repository inside another follows its own rules. If the rules or the index cannot be read, the folder shows with nothing dimmed.
- **Go to file (C5) [Proposed]:** it shows the files whose path contains every word typed, in any case. First the names that start with the last word, then the ones that contain it, then the ones where only the folders do. With several open projects, the results are in one group for each, the current project first and the others in the order of the sidebar. It shows up to 50 from each project, so that many results in one do not hide the others. The list of the current project is read again each time it opens. The list of an inactive project is read once after the project leaves the screen, and kept until it comes back. If a chosen file no longer exists, the app says so and updates that project's list. A project that cannot be read shows why in its group.
- **Symbolic links [Proposed]:** a link to a file inside the project opens that file. A link to a folder shows in the tree but does not expand, and C5 and C8 do not follow links, so there are no cycles or repeated results. Section 5 covers links that leave the project.
- **Hidden files [Proposed]:** files and folders such as `.github` show in the tree and are included in C5 and C8. The `.git` entry is the only one not shown.
- **Changed-line marks (C7) [Proposed]:** they compare the file on disk with the index, and View changes opens the unstaged diff. New and changed lines have the same mark, and a shorter one shows where lines went away. A file whose changes are all staged has no marks and no View changes button, and neither does an untracked file. A symbolic link has no marks, because the text on the screen is the one of the other file.

Rules for a regular expression in find in file (C10) **[Proposed]**, decided on December 31, 2026, for phase 10 of the roadmap:

- The option comes after match case and whole word, which work with it. It starts off, in each tab, and changing it searches again. It is also in the reading view (D5) and in a diff (G8), because the bar is the same.
- The regular expression has the rules of C8: the same syntax, one line at a time. One with a mistake finds nothing, and the bar shows the reason. An empty match is not counted or marked. It looks outside the interface thread, and stops at 10,000 matches, with a `+` after the total.
- A result of the project search opens the file with its options and its text in the bar, so all the matches of the file are marked, and not only the result.

Rules for the project search (C8):

- It searches the current project, for literal text. Three options next to the term change that, and start off: match case, use a regular expression and search every open project. Changing one searches again. A result is a line, with its first match marked.
- Each project keeps its own term and options. The search in every open project is only one, for all of them. Changing from one to the other takes the term and the options along.
- **Regular expression [Proposed]:** the syntax is the one of the Rust `regex` crate, without backreferences or look-around, so no expression takes exponential time. It looks at one line at a time, so `^` and `$` are the ends of each line, and nothing goes from a line to the next. An expression that also matches an empty text, such as `a*`, finds every line. One with a mistake finds nothing, and the reason shows in English. The file opens with the same expression in find in file (C10).
- **Every open project [Proposed]:** one project after the other, the current one first and the others in the order of the sidebar. Each file shows its project. A result in another project brings it to the screen, with the list and the keyboard in its side panel. The limit of results is for each project, so that many in one do not hide the others. A project that cannot be read shows why above the results. Closing a project takes its results away, and one that opens later comes in with the next search.
- Results show as they are found, in the order of the tree. Typing another term cancels the previous search. Enter searches again. Changes on the disk do not.
- It reads the current content on disk, without building an index or leaving a process running. **[Proposed]**
- It skips binary files, files in an unsupported encoding and files over 5 MB, and says how many were skipped because of size or encoding, and how many files and folders could not be read. **[Proposed]**
- It stops at 2,000 results and says there are more. **[Proposed]**
- In Markdown, the result opens in the source view so the line matches.
- There is no text replacement, here or in an allowed file.

Rules for searching only in some files (C11) **[Proposed]**, decided on December 31, 2026, for phase 11 of the roadmap:

- A second field, below the text to find, takes words. Only the files whose path inside the project has every word count, in any case, as in go to file (C5). An empty field means every file. On Windows, `\` works as `/`.
- A word is found anywhere in the path. So `.rs` also finds `notes.rst`, and `*` has no special meaning.
- The other files are not read. The limit of results and the number of skipped files are only about the ones that count.
- Changing the field searches again, and so does Enter in it. Without a text to find, it does nothing.
- It goes with the text and its options: each project keeps its own, and the search in every open project has one for all of them. It does not come back when the app opens again.
- When it leaves nothing to search, the panel says that no file has those words in its path, which is not the same as a text that was not found.

Rules for showing an image (C12) **[Proposed]**, decided on December 31, 2026, for phase 11 of the roadmap:

- The content says that a file is an image, and not its name. Any other binary file keeps its message (C6).
- The limits, a long GIF and the cleaning of an SVG are the ones of the local images of a document (section 4.3). An image over a limit says so in place of the image. One that is damaged, or an SVG that is too complex, says that it could not be opened. One that was already on the screen stays there, with a notice, as a text does (C9), except the image of an SVG, which has its source.
- It shows whole, at its own size or smaller, and never larger. There is no zoom. The background is the one of a document.
- **SVG:** a file with a name that ends in `.svg` opens in its source, as before, with the Image and Source buttons in the place of Reading and Source. The choice is only for that tab. A result of the search and a line (N1) go to the source. The image is the one on the disk, without the text that was not saved. Allowing the editing goes to the source.
- The tab follows the disk (C9), and comes back with the session (P5). Its path can be copied, without a line (N3), and it has the History button. It has no blame, find in file or symbols, and cannot be allowed (E4), except an SVG in its source.
- A diff and a file as it was in a commit (H7) do not show images. They keep the message for a binary file.

### 4.3 Documentation

| ID | Requirement | Done when |
| --- | --- | --- |
| D1 | Render Markdown | Headings, tables, lists, links, images and code blocks show formatted |
| D2 | Switch between reading and source | The choice applies to that tab |
| D3 | Follow relative links and anchors | The target file opens in a tab of the same project. `#section` and `other.md#section` scroll to the heading |
| D4 | Show local images | Only images inside the project folder are loaded |
| D5 | Find in the reading view | Ctrl+F shows the total, highlights the matches in the formatted text and moves to the next and previous one, without going to the source |

- **Reading view [Proposed]:** a `.md` or `.markdown` file opens formatted, and the Reading and Source buttons next to its path change it. Each view keeps its own place. "Open Markdown in" of the settings says which one comes first, and changing it also changes the open tabs where the person did not choose. The text uses the whole width of the main area, from the left, as the code does, and follows the document font, the text size and the line height of the settings. The code in it uses the code font. The arrows, Page Up, Page Down, Space, Home and End move the page. The YAML at the start of a document shows as a code block. Until version 0.13 the text was at most 760 px wide, in the middle. The whole width was decided on December 31, 2026, for phase 10 of the roadmap.
- **Find in the reading view (D5) [Proposed]:** decided on December 30, 2026, for phase 9 of the roadmap. It is the same bar of find in file (C4), with the same rules, except that it ignores the case in every alphabet and stops at 10,000 matches, as in C10. It looks in the text as the document shows it. So `**bold** text` is found as `bold text`, and the address of a link is not found. Going to the other view keeps the text to find, and looks again there. A document that shows only its source is searched there.
  - A new text to find goes to the first match from the top of the page. When the file changes, the search is done again and the page stays.
  - Going to the other view keeps the bar as it is, open or closed, and the keyboard goes to the text of the file.
  - The bar is of the app, in both views, because the one of GPUI Kit only works in its editor and does not follow the look of the app.
  - GPUI Kit does not highlight what is inside a block of HTML. A match there counts, and the page goes to the block.
- A document over 1 MB shows only its source, with a notice, because laying it out would freeze the window at each new width. **[Proposed]** On December 25, 2026, one of 958 KB took 0.9 s to show, 0.3 to 0.5 s for each new width, and the app took about 370 MB of memory. One of 34 KB took 0.07 s. On December 31, 2026, with the whole width of the window, one of 957 KB took 0.9 s to show and 0.2 s for each new width.
- **Hostile documents [Proposed]:** GPUI Kit calls itself once for each level, so a file of a few hundred bytes with many quotes, lists, HTML tags or marks of bold text inside each other would end the app with every project, and again each time the session opens it. So the core reads the document first, outside the interface thread, with the parser that GPUI Kit uses. One with more than 24 levels, with a paragraph or line of more than 200 KB, or that takes more than 5 seconds to check shows only its source, with the same notice as a document over 1 MB. A list counts as two levels, and so does bold or italic text. HTML that a browser may read in more than one way counts as if no tag closed.
- **Links inside the project [Proposed]:** the address must be relative, so one that starts with `/` or leaves the project does not open. A section goes to the top of the page, and opens the document in the reading view. Its name follows the rule of GitHub, and `id` and `name` in HTML also work. A name that is not there leaves the page where it is.
- **Local images [Proposed]:** PNG, JPEG, GIF, WebP and SVG, up to 20 MB and 40 million pixels. A GIF with more than that in all its frames shows only the first one. An image that changes on the disk changes on the page.
- An image that did not load shows its alternative text.
- External links open outside the app, after a click, and only with the `http`, `https` and `mailto` schemes. Any other scheme does not open, and the address stays visible.
- **Address of a link [Proposed]:** it shows when the mouse is over the link. After a click on a link that does not open, a notice above the document shows it, until the person closes it or follows another link. The app shows only its first 300 characters. In an address that opens, each character that is not plain ASCII, or has no place in an address, becomes its `%` code. So a letter of another alphabet cannot imitate a known site, and a quote cannot reach the command line of the browser.
- Remote images start blocked. A notice above the document names up to three of their sites, and its "Load images" button loads the ones in that document. The source shows the full address of each one. Until the click, the app makes no request.
- **Rules for loading them [Proposed]:** the choice lasts while the tab is open and is not saved. Only `https` addresses load, including after a redirect. The request carries no cookies and does not say which document asked. Nothing is written to disk. Whoever hosts the image sees the IP address of the person, and the notice says so. The size limits are the ones of local images. Each image has 30 seconds and up to 5 redirects, and at most 4 of a document load at the same time. An image loads when the page gets to it, so the notice also comes when the first one shows, and it does not know the sites further down. The system says which certificates to trust. An address with a user name or with a site that is not plain ASCII does not load. If the environment sets a proxy, the requests go through it.
- HTML inside Markdown is sanitized. Scripts never run.
- An SVG shows only what is inside it. The core removes its references to other files and addresses before the app draws it. An SVG inside another does not show. One that repeats itself too many times, or has more than 64 levels, does not show, because a few hundred bytes could take all the memory or end the app. The same happens when a `<style>` refers to a mask or a marker. **[Proposed]**
- `<details>` shows open, and GitHub alerts show as quotes. **[Proposed]**

### 4.4 Git changes

| ID | Requirement | Done when |
| --- | --- | --- |
| G1 | Recognize repositories | Works at the root, in a subfolder and in a worktree |
| G2 | Show the current branch | A detached HEAD shows the short hash. A repository with no commits has its own message |
| G3 | List changes grouped into "In conflict", "Unstaged" and "Staged" | The list matches the reference command below in the test repositories |
| G4 | Identify the type of change | M, A, D, R (renamed), T (type changed, such as a file replaced by a symbolic link), U (untracked) and C (in conflict), with the full name on hover and on focus |
| G5 | Show a unified or side-by-side diff | Additions and removals have both a color and a sign, and unchanged sections are collapsed |
| G6 | Update when the disk changes | The list and the diff reflect the change without reopening the project |
| G7 | Show a renamed file as one change, here, in a commit and in a comparison | The files and their old names match the ones of `git diff -M` in the test repositories |
| G8 | Find in a diff | Ctrl+F shows the total, highlights the matches on both sides and moves to the next and previous one |
| G9 | Ignore spaces in a diff | The added and removed lines match the ones of `git diff -w` in the test repositories |

The reference command for G3 is `git --no-optional-locks status --porcelain=v2 --find-renames --untracked-files=all --ignore-submodules=dirty -- .`, run in the opened folder. Only the tests run it, never the app. The only accepted differences are the filter cases and the repository owned by another user, both listed below.

Untracked files show in the "Unstaged" group, with the type U.

The top bar shows the branch, next to the name of the project: `main, no commits yet` without commits, and `Detached at` with the first 7 characters of the hash in a detached HEAD. Without Git it shows nothing, and if the core cannot read the branch, it says so. The branch updates with each change in the project and when the window becomes active. **[Proposed]**

Without Git, Changes says that the folder is not a repository and that its files can still be read. If the core cannot read the repository, it says so. Both follow the disk, like the branch. **[Proposed]**

Each row of Changes has the name of the file, its folder and the letter of the type, which becomes the full name in the selected row. The arrows go through the groups, and Enter opens the diff, or the file if it is in conflict, and keeps the keyboard in the list. The app reads the list again after each change in the project, and then waits twice the time that it took, so that a build does not compete with it. **[Proposed]**

The name of a Changes tab ends with `(changes)` or `(staged)`. The tab shows the unchanged lines around each change, and a button shows the others. In a file where the two versions have more than 5 MB together, only the 10 lines around each change are there, even when the settings ask for the whole file. The settings say how many lines show around each change and the format. A change there reaches the open tabs too, but a tab where the person chose Unified or Side by side stays with that choice. View file opens the file. The footer has the number of lines added and removed. Above the diff there are the same numbers and buttons for the previous and the next change, when the window has room for them. F7 and Shift+F7 bring the next and the previous change to the top of the page, and after the last one comes the first. These tabs do not come back when the app opens again. **[Proposed]**

The diff on the screen updates when the file or the repository changes, and one in another tab updates when it comes to the screen. The page stays at the same line number, but the unchanged lines that the person expanded are collapsed again, and the selection is lost. If the file is now in conflict, the tab says so and offers View file. **[Proposed]**

An untracked file shows as all added, and a submodule as the line with its commit, as in Git. A diff of a Git LFS file compares the pointers. When only the mode changed, the tab says so in place of the lines. **[Proposed]**

Rules for finding in a diff (G8) **[Proposed]**, decided on December 31, 2026, for phase 10 of the roadmap:

- It is the bar of find in file (C4), in every Changes tab: of the disk, of a commit and of a comparison.
- It looks in the added, removed and unchanged lines, also the ones that are collapsed. Going to a match in a collapsed part expands it. An unchanged line counts once. Side by side shows it twice, and only the one on the right has the mark.
- Where the diff has only the lines around each change, because of its size, it looks only in those lines, and the bar says so.
- When the diff changes, the search is done again and the page stays.

Rules for ignoring spaces in a diff (G9) **[Proposed]**, decided on December 31, 2026, for phase 11 of the roadmap:

- A button above the diff, in every Changes tab, turns it on and off. It works from the keyboard, and looks like the Blame button while it is on (section 8). Without room for its name, it shows only its icon. A file in conflict has no diff, so its tab does not have the button.
- It starts off. The choice is for every diff of the project, until the project closes, and is not saved, so that the app never opens hiding a change.
- The rule is the one of `git diff -w`: two lines are the same when only their spaces and tabs differ, also in the middle and when one has none. So `foo(a, b)` and `foo(a,b)` are the same. CRLF and LF are the same too, and so is a last line with or without its line break. A new empty line still counts.
- An unchanged line shows the text of the new version, as in Git. Side by side, the left side has it too, so its spaces may not be the ones of the old version.
- When only spaces changed, the tab says so in place of the lines, with a button that turns it off.
- The numbers of lines added and removed, F7, find in a diff (G8) and the limit of a large diff (section 6) are about the lines that show. So turning it off may ask before it shows a large diff, but not in a tab where the person already agreed.
- The list of changes (G3), the renamed files (G7), the changed-line marks (C7) and the blame do not change. So a file in the list may have a diff without lines.

Cases v1 must handle:

- **Subfolder of a repository:** Changes lists only what is inside the opened folder and says that the repository is larger. **[Proposed]**
- **Permission change:** shows as M, and the diff shows the old and the new mode.
- **Merge conflict:** the file shows in the "In conflict" group. It opens as text, with a notice and the conflict lines marked: the ones with `<<<<<<<`, `|||||||`, `=======` and `>>>>>>>`, only when they come in the order that Git writes them. A Markdown document in conflict shows its source, unless the person chose Reading in that tab. A file without these lines, such as when one side deleted it, has another notice. Both go away when Git no longer says that the file is in conflict. **[Proposed]**
- **Renamed file:** a deleted file and an added one with at least half of the content in common show as one change, with the type R and the new name. The row also has the old path, after an arrow, and the diff compares the two and says the old path above the lines. A file only moved to another folder counts too. The rules are the ones of `git diff -M`, whatever the configuration of Git says. **[Proposed]**
    - An untracked file is not compared, as in Git. A file renamed outside Git shows as D and U until someone stages it.
    - Copies are not detected. Neither is a file that comes from outside the opened folder, which shows as added.
    - With more than a million pairs of files left to compare, only the ones with the same content, or with a name that nobody else has, count. This limit is the one of Git.
    - These limits are only of the app, so that a project cannot use all the memory or time: only the same content counts for a file over 10 MB, or when the files left to compare have more than 200 MB together. A file missing in a partial clone is also compared only by its content, and never downloaded.
    - On December 28, 2026, comparing 1,000 deleted files with 1,000 added ones of 10 KB, all different, took 2 s, outside the interface thread. It took 2 ms when they had the same content.
    - An open tab stays with the old name while the old version does not have the new one. After the commit, it has nothing left to compare.
- **Submodule:** shows as a single item, and only when its commit differs from the recorded one. Changes to files inside it are not reported.
- **Line endings:** CRLF-only differences follow the repository configuration.
- **File encoding set in Git:** when `.gitattributes` defines `working-tree-encoding`, the core converts the file before comparing it. If it cannot, the file shows "Could not compare". **[Proposed]**
- **Git LFS:** if the content was not downloaded, shows the pointer and says so. If it was downloaded, the core compares its size and SHA-256 hash with the pointer, without running the LFS program.
- **Other external filters:** the app does not run them. When the file cannot be compared without the filter, it shows "Could not compare" instead of a type of change. A file with the same date and size as in the index counts as not changed.
- **Partial clone:** if a Git object is missing locally, the app says so and never downloads it.
- **Sparse checkout:** a file left out of the working folder by Git does not show as deleted. This also works with a sparse index.
- **Untracked repository inside the project:** shows as a single item, as in the reference command, without listing its files.
- **SHA-256 and reftable repositories:** Git plans to make both formats the default for new repositories, and both work like the others. If the repository keeps its references in another format, or names another folder for them, Changes says the format is not supported and reading files still works.
- **Repository owned by another user:** Git refuses to open it unless `safe.directory` allows it. The app shows its changes, because it never runs programs from the repository, and does not read `safe.directory`. **[Proposed]**
- **File that cannot be shown as text:** for a binary file or an unsupported encoding, the diff tab says so and shows the old and the new size in bytes, as Git keeps the file, without the content. One such version is enough. **[Proposed]**
- **Very large file:** if either version is over 50 MB, the diff gives the same warning as section 6 before opening. A binary file says that it is binary instead. **[Proposed]**

### 4.5 Settings

| ID | Requirement | Done when |
| --- | --- | --- |
| S1 | Open settings from the sidebar or with Ctrl+, | Closing goes back to the same file and position |
| S2 | Apply each change right away, in every project | There is no save button, and the choice remains after reopening the app |
| S3 | Choose the language | The interface changes without a restart. "System" uses the first language of the person that the app has, and English without any. Any Portuguese counts as the one of Brazil |
| S4 | Choose the theme: system, light or dark | With "System", the app follows a change made in the system without a restart |
| S5 | Type the code font and the document font | Accepts the name of any installed font. An empty field uses the system font. If the font does not exist, the screen says so and the app uses the system font |
| S6 | Restore defaults | Every option goes back to the value in the table below |

Options other than language, font and theme are **[Proposed]**.

| Section | Option | Values | Default |
| --- | --- | --- | --- |
| General | Language | System, English, Portuguese (Brazil) | System |
| General | When the app opens | Resume where I left off, start empty | Resume where I left off |
| Appearance | Theme | System, light, dark | System |
| Appearance | Code font | Typed name | Empty (system monospace) |
| Appearance | Document font | Typed name | Empty (system font) |
| Appearance | Text size | 13 to 20 px | 14 px |
| Appearance | Line height | Compact, normal, relaxed | Normal |
| Appearance | Ligatures | On, off | On |
| Reading | Wrap long lines | On, off | Off |
| Reading | Line numbers | On, off | On |
| Reading | Tab width | 2, 4, 8 | 4 |
| Reading | Open Markdown in | Reading, source | Reading |
| Diff | Format | Unified, side by side | Unified |
| Diff | Lines around each change | 3, 10, whole file | 3 |

- The settings take the place of the project on the screen, and the project comes back as it was. Ctrl+, and the button in the sidebar open and close them, and Esc closes them, from the top bar and the sidebar too. Going to a project also does. The top bar keeps showing the project. In the list of sections, the arrows open each one, and Page Up and Page Down scroll it, because the shortcuts have nothing for Tab to stop at. An option with a few values shows all of them, and each theme shows as a small window with its colors. **[Proposed]**
- Restoring the defaults reaches every section and does not ask first. **[Proposed]**
- To start empty, the projects of the last time become recent ones, without their tabs. **[Proposed]**
- The app does not include or download fonts. The interface always uses the system font.
- The typed name stays saved even if the font is uninstalled, and applies again when the font is back. The app may only notice it after it opens again.
- The preview in Appearance shows some code and a sentence, each one in its font. **[Proposed]**
- Suggesting installed fonts as the person types is a possible improvement, not required in v1. **[Proposed]**
- A line of code is 1.45, 1.65 or 1.9 times the size of the text: compact, normal and relaxed. The text of a document is 1.5 px larger than the code, because it is easier to read. In a diff the height of a line is always 1.6, which GPUI Kit does not let the app change. **[Proposed]**
- The text size changes the code and the documents, and not the rest of the interface. After a change of the size, the line height, the wrapping or the width of the tabs, the same text stays at the top of the page.
- The theme button in the top bar goes through the three choices. From the system theme, the first click always changes the colors, and the third goes back to following the system.
- In v1, shortcuts are listed for reference, in the last section, and cannot be changed. The list shows the keys that the app really uses on that system.
- Settings live in a text file in the user's configuration folder, with one `name = value` in each line. An invalid value falls back to the default without blocking startup. The app reads the file only when it opens, and writes all of it after each change. If it cannot, the footer says so.
- The file is `readtree/settings.txt`, inside `~/Library/Application Support` on macOS, `%APPDATA%` on Windows, and `$XDG_CONFIG_HOME` or `~/.config` on Linux.

### 4.6 Commit history

| ID | Requirement | Done when |
| --- | --- | --- |
| H1 | List the commits that lead to the current one, or to the last one of another branch | The list has the commits of `git log`, in the same order, in the test repositories |
| H2 | Show the message of a commit and the files it changed | The files and their types match `git diff -M` between the commit and its first parent |
| H3 | Show the diff of each file of a commit | The lines match the ones of Git |
| H4 | Follow the repository | A new commit or another branch shows without reopening the project |
| H5 | List only the commits that changed one file | The list has every commit of `git log --follow`, in the same order, in the test repositories, and the ones that Git leaves out when only one side of a merge renamed the file. The other differences are in the rules below |
| H6 | Find a commit by its message, its author or its hash | The list has the commits of `git log -i -F --grep`, with the ones of the author and the one of the hash, however old they are |
| H7 | Show a file as it was in a commit | The text is the one of `git show commit:file`, and it cannot be edited |
| H8 | Copy the hash of a commit | The clipboard has the whole hash, and H6 and B6 find the commit with it |

The rules below are **[Proposed]**:

- History is the fourth tab of the side panel. In a narrow panel the names of the tabs are cut, and show whole on hover. Each commit has the first paragraph of its message in one line, the author and the day. The day is the one of the author, in the time zone of the author, as in Git. The order follows the date when each one was committed, so the days may not be in order.
- The commit that the mouse or the arrows select shows below the list: the whole message, the author, the start of the hash, the date and the files. The files follow the rules of temporary tabs (P2).
- When that part opens or changes its size, the list scrolls so that the selected commit stays whole on the screen.
- The diff opens in a Changes tab, with the start of the hash after the name of the file. It has everything of section 4.4 for a diff, and does not follow the disk, because a commit does not change. View file opens the file as it is now.
- The list reads 100 commits at a time, and more when it gets near the end. It reads the history again when the panel shows and after each change in the project. The selected commit stays selected, and goes away if it is not in the current branch anymore.
- **Merge:** the files are compared with the first parent, and the panel says so. It has no files when the merge brought nothing to that side.
- **First commit:** every file shows as added.
- **Subfolder of a repository:** it lists only the commits that changed the opened folder, and only the files in it, and says so. When one side of a merge has the same folder as the merge, only that side is followed, as `git log -- .` does.
- **Shallow clone:** the list ends where the clone was cut, and the last commit shows every file as added, as in Git.
- **Partial clone:** a commit or a file that is missing locally is never downloaded, and the app says so.
- What `git replace` changes has no effect, and a message in another encoding than UTF-8 may show some wrong letters. A message shows up to 100,000 characters.
- On December 27, 2026, in a repository with 100,000 commits, the first ones came in 13 ms, and finding the only commit of a folder took 2.8 s, outside the interface thread.

Rules for the history of a file (H5):

- The History button, next to the path of a file, opens the History panel with only the commits of that file, even when the side panel was hidden, and the keyboard goes to the list. The panel shows its path in place of the two branch fields, with a button that goes back to all the commits. A project without Git does not have the button.
- It starts at the current commit, whatever branch the panel had before. Going back to all the commits brings that choice back. The text to find (H6) goes away both times, because it was about the other list.
- It follows a renamed file, with the rules of G7. After a merge, each side has its own name for the file. `git log --follow` has only one name at a time, so it leaves out what the other side did under the old name.
- It does not follow a copy: a new file that is like another one, which is still there, starts in the commit that added it. `git log --follow` goes on with the commits of the other one.
- A file that was deleted and came back with the same name has the commits of both times, as in Git. When a folder had that name in between, the commits of that folder do not count.
- As in Git, a merge does not show, even if it changed the file to solve a conflict.
- The files of the selected commit are all there, and the one of the list starts selected.
- It is about the commits, and not about the disk. A file that is in none, such as an untracked one or one with a new name that was not committed, has an empty list, and the panel says so.
- **Subfolder of a repository:** the commits from when the file was outside the opened folder also show, but without that file, because the app shows only what is inside.
- On December 29, 2026, in a repository with 100,000 commits, the 557 of a file took 3.8 s, with the first ones in 0.2 s. For a file with only two commits, the first one came in 1.9 s and the reading ended in 3.7 s. All of it is outside the interface thread.

Rules for finding a commit (H6):

- A field above the list takes the text. It looks in the whole message and in the name of the author, without a difference between upper and lower case. With four or more characters that a hash can have, it also finds the commits whose hash starts like that. As in Git, the text must be in one line of the message. Spaces around it do not count, and it does not look in the email address of the author.
- It works on what the list has: a branch, a comparison or a file. In a comparison, the "All the changes" row is not there while the field has text.
- It reads the history to the end, outside the interface thread, and the commits show as they are found. The panel says while it is still looking. Another text, or an empty field, stops it. An empty field brings back the first commits, so a selected commit that is older than them does not stay selected.
- The field is empty when the app opens again.
- On December 29, 2026, in a repository with 100,000 commits, the first results came in 0.1 s, and looking in all of them for a text that none has took 2.1 s, outside the interface thread.

Rules for a file as it was in a commit (H7):

- A diff of a commit or of a comparison has one more button next to View file, which still opens the file as it is now. The new one opens the version on the new side or, for a deleted file, the last one that was there.
- The button is View version, and its hint has the hash. It opens a temporary tab, with the start of the hash after the name, as `main.rs at 1a2b3c4`, and the keyboard goes to it. The tab with the changes stays. For a deleted file, the hash is the one of the commit that still had it.
- It has colors, find in file and copying the path (N3), and does not follow the disk. It has no changed-line marks, and E1 does not apply (E4). Its blame is the one of that commit (L4). A line without a name in go to file is one of a file of the disk, so it finds nothing there, and the tab does not come back when the app opens again.
- A Markdown document shows only its source, because its images and links would be the ones of now.
- The limits of section 6 for large files, and the messages for binary files and unsupported encodings, are the same. A Git LFS file shows its pointer, because Git keeps only that. A symbolic link and a submodule do not have the button.

Rules for copying the hash (H8), decided on December 31, 2026, for phase 11 of the roadmap:

- The start of the hash is a button, in the selected commit of the History panel and in the bar of the blame. A click copies the whole hash, and the keyboard reaches it too. There is no shortcut.
- The footer says that it was copied, for 5 seconds, as in N3. The hint of the button says what it does.
- A line that is not committed yet has no hash, so there is no button. In "All the changes" of a comparison there is none either.

### 4.7 Comparison of branches

| ID | Requirement | Done when |
| --- | --- | --- |
| B1 | Choose a branch, and another one to compare it with | The list has the branches of `git branch --all`, and works from the keyboard |
| B2 | List the commits that only the branch has | The list has the commits of `git log base..branch`, in the same order, for every two branches of the test repositories |
| B3 | Show the files that the branch changed, and the diff of each one | The files and the lines match `git diff -M base...branch` |
| B4 | Follow the repository | A new commit in one of the two shows without reopening the project |
| B5 | Choose a tag in place of a branch, in both fields | The list has the tags of `git tag`, and B2 and B3 match Git with them too |
| B6 | Choose any commit in place of a branch, in both fields | Typing the start of a hash offers that commit, and B2 and B3 match Git with it too |

The rules below are **[Proposed]**:

- Two fields at the top of History choose the branches. The first one starts as the current branch, whatever it is, and the second one as none, which shows the history of the first. Both find a branch by part of its name. The choice stays while the project is open, and does not come back when the app opens again.
- The list has the branches of this computer by name, and then the ones of others, as Git had them after the last `git fetch`. The app never asks another computer for them. `origin/HEAD` is not there, because it is another name of one of the others.
- The tags come last, by name, and each one says that it is a tag, because a branch may have the same name (B5). A tag that does not lead to a commit is in the list, and choosing it says why there is nothing to show.
- **Any commit (B6):** with four or more characters that a hash can have, the list also offers the commits whose hash starts like that, after the branches and the tags, each one with the first paragraph of its message. A commit that no branch leads to anymore is offered too, if it is still in the repository. The choice stays at that commit. It was decided on December 31, 2026, for phase 10 of the roadmap.
- With two branches, the first row is "All the changes", selected from the start. Its files are the ones that the branch changed since it left the other one, as in a pull request: what only the other branch changed is not there. The commits come below, and work as in section 4.6.
- A diff of "All the changes" opens in a Changes tab, with the start of the hashes of the two commits after the name of the file. The tab stays with these two commits, even if the branches go on.
- **No commit of its own:** when the other branch already has everything, the panel says so.
- **More than one commit in common:** after merges in both directions, the files are compared with the newest one, as in Git.
- **No commit in common:** the files of the two branches are compared directly, and the panel says so. This also happens in a shallow clone that was cut after the branches parted.
- **Branch that went away:** the panel says so, and the field asks for another one.
- **Subfolder of a repository:** as in section 4.6, only the commits and the files of the opened folder show. For a merge with commits that the other branch also has, the list of Git may depend on the dates of the commits. The one of the app does not.
- **Wrong dates:** when more than 100 commits in a row have a date before the one of their parent, the list may have commits that both branches have. Git has the same limit, with fewer commits.
- On December 27, 2026, in a repository with 100,000 commits, a comparison took 11 ms when the branches parted 10 commits before the end, and 0.47 s when they parted near the start, outside the interface thread.

### 4.8 Blame

| ID | Requirement | Done when |
| --- | --- | --- |
| L1 | Show which commit wrote each line of a file | The commit of each line, and the name that the file had in it, match `git blame` in the test repositories |
| L2 | Go from a line to its commit | View commit opens what that commit changed in the file, from the keyboard too |
| L3 | Follow the disk and the repository | A line changed on the disk, or a new commit, shows without a click |
| L4 | Go to the blame from before a commit | From a line, one click opens the file as it was before the commit of that line, with its blame, which matches `git blame commit^` in the test repositories |
| L5 | Skip the commits that the repository asks to ignore | With `blame.ignoreRevsFile` set, the commit of each line matches `git blame` in the test repositories |

The rules below are **[Proposed]**:

- The Blame button, next to the path of a file, shows and hides it in that tab. It is off in a new tab, and when the app opens again. A Markdown document has the button only in its source, and a project without Git has none.
- A column to the left of the text has the author and the day of each run of lines from the same commit. They stay on the screen while some line of the run does. In a window without room for the column, only the bar below shows.
- A bar above the text has the commit of the line with the cursor: the first paragraph of its message, the author, the day and the start of the hash. The arrows go through the lines, and a click in the column takes the cursor to that line. The other lines of the same commit stand out in the column.
- View commit opens the diff of the file in that commit, compared with the first parent, as in section 4.6. It is not there when the file was outside the opened folder at the time.
- It is about the file on the disk. A line that is in no commit says "Not committed yet", and so does every line of an untracked file. During a merge, the lines that come from the other branch already have their commit.
- The rules are the ones of `git blame` without options: it follows a renamed file, also when only the index knows the new name, and not lines moved or copied from another file. Apart from `blame.ignoreRevsFile` (L5), the configuration of Git has no effect.
- **Symbolic link:** it has no commits, because the text on the screen is the one of the other file. The same happens with a downloaded Git LFS file, because Git keeps only its pointer.
- **Shallow clone:** the lines from before the cut show the last commit that is there, as in Git.
- **Partial clone:** if an old version of the file is missing locally, the bar says so and nothing is downloaded.
- On December 28, 2026, the lines of 422 files of 4 real repositories, with 505 to 5,480 commits, were the same as in Git 2.98. The slowest file took 0.4 s, and one in a repository with 100,000 commits took 0.9 s, outside the interface thread.

Rules for the blame from before a commit (L4) **[Proposed]**, decided on December 30, 2026, for phase 9 of the roadmap:

- The bar has one more button, Blame before, next to View commit. It opens the file as it was in the first parent of that commit, in a tab as the one of H7, with the blame on. The cursor goes to the line that was in the same place, or to the closest one. The tab on the screen stays, also when it was a temporary one.
- The same button is there too, so the person can go further back. Going back (N2) returns to the line where they were.
- It follows a renamed file, with the name that the parent had.
- The button is disabled when there is nothing before: the commit added the file, the file was outside the opened folder in the parent, or the line was not committed yet. In a shallow clone, the lines from before the cut have the button, because the commit still names its parent, and the tab says that it is missing locally. Nothing is downloaded.
- Every tab of H7 has the Blame button, off at first, except the ones opened from here. The commit of the tab does not change, so this blame does not follow the disk.

Rules for the commits to ignore (L5) **[Proposed]**, decided on December 30, 2026, for phase 9 of the roadmap:

- A line that an ignored commit changed goes to the commit before it, as Git does. When there is no such line, it stays with the ignored commit.
- **Which line it was before:** the one of Git, found by the pairs of letters that two lines share. It looks first at the lines that the commit replaced, in order, and then in the whole file from before the commit. It is a guess, in Git too: a line may go to one that only looks like it.
- As in Git 2.98, a file named `.git-blame-ignore-revs` in the root of the repository counts without any configuration, and the ones that `blame.ignoreRevsFile` names are added to it. An empty value forgets the ones before it, that file too. An older Git, such as 2.56, needs the configuration, and an empty value after the others forgets nothing there, so its `git blame` may differ from the app.
- A path that starts with `:(optional)` may name a file that is missing. A tag stands for its commit, and a hash that is not here has no effect.
- The configuration of the repository comes from the project, so it is not trusted. The core reads only a regular file whose real path is inside the repository folder. The configuration of the person may name a file anywhere, and one inside the repository has the same check. A file that is missing, outside the repository, over 1 MB or with a line that is not a full hash is not used, the others still are, and the bar says that the commits to ignore could not be read. Git stops at most of these.
- On December 30, 2026, with a random half of the commits ignored, some 185,000 lines of 1,000 files of 4 real repositories were the same as in Git 2.98. A commit that changed the indentation of 20,000 lines took 0.2 s, and one that replaced 20,000 lines with others that look like nothing before took 17 s, against 30 s in Git. It is outside the interface thread, and hiding the blame stops it.

### 4.9 Rare cases

Known limits that few people should meet. Each one has a comment in the code, with `shortcut:`, that says how to fix it. **[Proposed]**

- **Name that Windows does not accept:** on Windows, if Git tracks a file with a name such as `a:b`, Changes shows an error in place of the list.
- **Name in another Unicode form:** a tracked file whose name on the disk has its accents written in another way than in Git also shows as untracked. It may show as ignored too, if a rule matches it.
- **Configuration in more than one file:** the files that the configuration of the repository includes are not read, so an option that is only there has no effect.
- **Conflict marks of another size:** only the marks with seven characters are found. `conflict-marker-size` of `.gitattributes` has no effect.
- **CRLF in a huge file:** a file over 500 MB is compared without converting its line endings, so it may show as changed.
- **More than 2 million files and folders in a commit:** the app refuses to list them, because such a repository was probably made to fill the memory.
- **Git rules above the opened folder:** in a subfolder, a change in a `.gitignore` above it counts only when the window becomes active. So does a repository created above the folder.
- **Path that is not valid text:** `readtree` does not open it in a window that is already open.
- **Heading inside a list or a quote:** a link to it leaves the page where it is.

### 4.10 Editing an allowed file

Decided on December 29, 2026, for phase 7 of the roadmap. The reasons are in `adr/0001-edit-only-an-allowed-file.md`.

It is for a small fix found while reading, such as a typo or a value in a configuration file.

| ID | Requirement | Done when |
| --- | --- | --- |
| E1 | Allow the editing of one file | Every file opens locked. Allowing one leaves all the others locked, and writes nothing |
| E2 | Save the file | Only that file changes on the disk, only after the shortcut, and only in what the person edited |
| E3 | Never lose text without asking | A change on the disk, locking the file, closing its tab or its project, and quitting all keep the text that was not saved, or ask first |
| E4 | Refuse what must not change | The core refuses each case of the list below, even if the interface asks |
| E5 | Keep the text when the app has to close without asking | After quitting from the Dock of macOS, or ending the session of the system, the text that was not saved is there when the app opens again, and the file of the project did not change |

Rules for allowing (E1):

- The footer shows "Read-only" as a button. It, or Ctrl+E, allows the editing of the file on the screen, without a confirmation. The same button or shortcut locks it again.
- While the file is allowed, the footer says "Editing" and its tab has a mark. Text that was not saved has another mark in the tab. Neither depends on color alone.
- The editing permission belongs to the tab. It ends when the tab closes, and does not come back with the session (P5), except with a draft (E5).
- Allowing a file in a temporary tab keeps the tab. Otherwise, the next click in the side panel would take its place.
- In an allowed file, Tab indents, with a tab if some line of the file starts with one and with spaces if not, and Esc takes the keyboard out of the editor. In a locked one, Tab still goes to the next panel.
- A Markdown document is edited only in its source. Allowing it in the reading view goes to the source. The reading view then shows the text that was not saved, as a preview.

Rules for saving (E2):

- Ctrl+S saves, and so do the buttons of the notices and questions of E3. Nothing else writes, and there is no automatic save. Typing a quote or a bracket does not add the other one.
- The file keeps its encoding, its byte order mark, and its last line break or the lack of one. The app does not remove spaces or format anything.
- In a file where every line ends with CRLF, the new lines do too. In a file with both kinds, the lines that are there do not change, and the new ones end with LF.
- The core writes in the file itself, without another file next to it. The permissions, the owner and the hard links stay. A power cut in the middle can leave the file incomplete.
- If saving fails, the text stays on the screen as not saved, with the reason. If the write had already started, the notice says that the file may be incomplete.

Rules for text that was not saved (E3):

- Without such text, the tab follows the disk, as in C9.
- With it, a change on the disk does not touch the text. A notice offers to reload the file, which discards the text, or to save over it.
- Right before writing, the core compares the disk with the version that was read, and refuses if they differ. Saving over is only for the version that the notice was about, so another change asks again. A change between this check and the write is not seen.
- If the file was deleted, the text stays with a notice, and saving is refused, because the app does not create files.
- Locking the file, closing its tab or its project, and quitting offer to save, discard or cancel, only when there is such text. The keyboard starts in Cancel. If saving fails, nothing closes, and the file comes to the screen with the reason.
- If the app or the system stops in the middle, the text that was not saved is lost. When the system closes the app in order, E5 keeps it.
- The changed-line marks (C7) are the ones of the last save, and move with their lines. Blame is hidden. Both are read again after saving. The project search and the diffs read the disk, so they do not show such text.

What cannot be allowed (E4):

- Anything inside `.git`.
- A symbolic link, or a file reached through one.
- A file over 5 MB.
- A file that the app cannot show as text: binary, in an unsupported encoding, or without permission to read.
- A diff, or a file as it was in a commit.
- A file without permission to write. The core opens it for writing when the person allows it, without writing, and says why it was refused. It checks again when saving, and never changes a permission.

A file that Git ignores, such as `.env`, can be allowed.

Rules for drafts (E5), decided on December 30, 2026, for phase 9 of the roadmap. Until then there were no drafts:

- GPUI does not let the app ask first in these two cases: macOS only says that the app is closing, and on Windows GPUI accepts the end of the session. It still lets the app work for a moment, which is when the session is saved.
- In that moment, the core writes the text that was not saved in the folder of the app, next to the session, and never in the project. It is the only time that a draft is written: a crash or a power cut still loses the text.
- A draft may have a secret, such as the one of a `.env`. Only the user of the system can read the file, and the core erases it as soon as the text is saved or discarded. Until then it stays, as it was when the app closed.
- A draft has the project, the path inside it, the text, and which version of the file it started from. The core checks the project and the path again when it reads them, with the rules of E4.
- When the app opens again, the file of the draft opens allowed, with its text as not saved, even when the settings say to start empty: then only the projects with a draft open. The footer says that the text was recovered, until the person saves or discards it. Nothing is written until the person saves.
- If the file changed meanwhile, or is not there anymore, the notices of E3 show. If it cannot be allowed anymore, the text shows with the reason, and saving is refused, so that the person can copy it.
- If the folder of the project is not available, the draft waits until it is, and quitting does not ask about it. Removing that project asks before it discards the draft.
- If the draft cannot be written, the text is lost, and nobody is there to be told.

### 4.11 Navigation

Decided on December 29, 2026, for phase 8 of the roadmap.

| ID | Requirement | Done when |
| --- | --- | --- |
| N1 | Go to a line | `main.rs:42` in go to file, and `readtree src/main.rs:42` in the terminal, open the file with the cursor in line 42 |
| N2 | Go back and forward | After following a link, a result or a name, one shortcut returns to the same file and place, and another one goes forward again |
| N3 | Copy the path of the file | The clipboard has the path inside the project, with or without the line, and N1 accepts what was copied |
| N4 | See the way back and forward on the screen | Two buttons do the same as the shortcuts of N2, and are disabled when there is nowhere to go |
| N5 | Go to a symbol of the file | `@name` in go to file lists the functions, types and headings of the file on the screen, and choosing one goes to its line |
| N6 | See the file on the screen in the tree | After going to a file by its name, a result or a link, its folders are open in Files and its row is selected |

The rules below are **[Proposed]**.

Rules for going to a line (N1):

- The line comes after the name, as `name:line` or `name:line:column`, which is how compilers write it. Both count from 1, and the column counts characters. A number after the end goes to the end, and zero counts as 1.
- In go to file (C5), only `:line` or `:line:column`, without a name, goes to that line of the file on the screen.
- A name can also end like that. In go to file, if some path contains the text as it was typed, the text is only a name. In the terminal, a path that exists as it was typed is only a path.
- In the terminal, a line after a folder is an error, as is a path that does not exist (P7). The line also reaches a window that is already open.
- A Markdown document opens in its source, as with a result of the search (C8). A large file goes to the line after the person opens it. A file that cannot be shown as text shows its usual message.

Rules for going back and forward (N2):

- Going to another tab keeps the place that the person left, also when closing a tab brings another one. So does a jump inside the same file: to a line, to a section of a document or to a result of the project search. Moving the cursor, scrolling and find in file do not.
- A place is the tab, with its cursor and its scroll position, and the view of a Markdown document. If the file changed meanwhile, it goes to the same line, or to the last one.
- Each project has its own places, up to 100, and they do not come back when the app opens again. Going to another project is not a step, because Ctrl+1 to Ctrl+9 already do it.
- Going to a new place after going back forgets the ones forward.
- If the tab of a file was closed, the file opens again in the temporary tab, locked. A Changes tab or a file as it was in a commit (H7) that was closed, and a file that is not there anymore, are skipped.
- Going back never closes a tab, locks a file or touches text that was not saved (E3). With nowhere to go, the shortcut does nothing.

Rules for copying the path (N3):

- One shortcut copies the path, and another one the path with the line of the cursor, as `src/main.rs:42`. With a selection, it is its first line. The footer says what was copied, for 5 seconds.
- The path starts inside the project and uses `/` on the three systems. The absolute path is never copied, because the interface does not have it (section 5).
- In the reading view and in a diff there is no line, so both shortcuts copy only the path. In a diff, it is the path of the new version.
- A path with a line break or another control character is not copied, and the footer says so. The name comes from the project, and pasting it in a terminal could run a command.
- **By clicking [Proposed]:** decided on December 30, 2026, for phase 9 of the roadmap. A click in the path above the file does the same as the shortcut that copies only the path, with the same message in the footer. The path is a button, so the keyboard reaches it too, and its hint has the shortcut.

Rules for the buttons to go back and forward (N4), decided on December 30, 2026, for phase 9 of the roadmap:

- They are in the top bar, after the button of the side panel, only with an icon, and their hints have the shortcut.
- They are about the project on the screen. Every place left may be one that N2 skips. Then the button is still enabled and does nothing, as the shortcut.

Rules for going to a symbol (N5), decided on December 31, 2026, for phase 10 of the roadmap:

- In go to file (C5), a text that starts with `@` is about the file on the screen. `@` alone lists all of its symbols, in the order of the file, and more text keeps the ones that have every word, in any case. Each one has its kind and its line. To find a path that starts with `@`, such as a package, type it without the `@`.
- Choosing one goes to its line, and N2 returns from it.
- **Languages:** C, C++, C#, Go, Java, JavaScript, TypeScript, PHP, Python, Ruby and Rust, with the grammars that give the colors, so nothing else has to be read. In Markdown, the symbols are the headings, and choosing one in the reading view scrolls to it, as in D3. For any other language, the list says that it has no symbols for it.
- It reads the names in the text, and not what the program means. So it is not a language server, does not go to a definition in another file, and may miss what a macro creates.
- In an allowed file, it uses the text on the screen, also when it was not saved. A diff, and a file without colors because of its size, have no symbols. A file as it was in a commit (H7) has them.
- It reads the file outside the interface thread, and stops after a limit of time, because the file is not trusted.

Rules for showing the file in the tree (N6), decided on December 31, 2026, for phase 11 of the roadmap:

- When a tab comes to the screen, Files opens the folders that lead to its file, selects its row and scrolls only if the row is not visible. It has no button and no setting.
- The keyboard stays where it was, and the side panel does not change from Changes, Search or History to Files. If Files is not on the screen, this happens when it shows.
- It happens once for each time that a tab comes to the screen. So a folder that the person closes after that stays closed, also when the disk changes. Going to another project and back leaves the tree as it was (P2).
- It opens folders and never closes one. Each folder is read outside the interface thread, one after the other. If another tab comes to the screen meanwhile, only the last one counts.
- A folder that cannot be read shows its error, and the selection stops there. A file that is not on the disk anymore changes nothing.
- A diff and a file as it was in a commit (H7) show the file with that path, if it is there.

## 5. Read-only guarantee

This is the core promise of the product and must be verified by a test: **the app writes only in the file that the person allowed, and only when the person saves it.**

1. The interface never touches the disk. It only calls functions of the core, and the only one that changes a project saves an allowed file. Both run in the same process, so nothing blocks this at run time: the interface is a separate crate, and an automated check fails if it uses `std::fs`, `std::process` or `std::net`. The one thing it asks from the system is to open the address of a link that the person clicked, in a single place, after the core checks it (section 4.3).
2. The core exposes no function that creates, moves or deletes a file of a project, and only one that writes in one: it saves an allowed file (section 4.10). It is alone in its own source file, takes a project and a path inside it, and makes the checks of E4 itself. The core also writes the files of the app: the settings, the session, the drafts (E5), which it also erases, and the lock and the requests of the terminal command (P7). None of these accepts the path of a file from the interface.
3. The app does not run the `git` binary, nor any hooks, filters, `textconv` or other programs configured in the repository. The terminal command starts only the app next to it, and an external link opens in the program that the system has for it.
4. Reading the status does not write the index. The regular `git status` command may update `.git/index`; the app must not.
5. The files of the app live in the app's own folders under the user's profile, never inside the project. If the user opens a folder that contains them, those app files are the only exception.
6. Symbolic links that point outside the project folder show in the tree but are not followed. Section 4.2 covers links that stay inside.
7. The core reads outside the project folder only for the fonts of the system, which the text of an SVG needs, and for Git: the repository data of a subfolder or worktree, and the user's and the system's Git configuration, ignore and attributes files, with the lists of commits to ignore that they name. The system configuration can define `core.autocrlf`, and its location depends on how Git was installed: the core looks for it without running `git`. The interface cannot request those paths.
8. Only the core adds a project, from the system folder picker, the terminal command, or the session and recent projects it saved itself. The interface refers to a project by an identifier and to a file by its path inside that project, never by an absolute path. **[Proposed]**
9. A path that comes from the project, such as an image address or the target of a symbolic link, is checked as text before any disk call. A path that names another computer (`//host/file`, `\\host\file`) is always refused, and an address in Markdown must be relative. On Windows, only looking up such a path already connects to that computer, and may offer the user's credentials to it. **[Proposed]**

**Required test:** before and after an automated session, record the list of files and folders, the modification date of each one and the hash of every file, including those in `.git`. Nothing may change, appear or disappear. Another session allows one file and saves it: only that file may change, only in the edited bytes, and nothing may appear. For a worktree or subfolder, the test also covers the repository data outside the project. One session uses the project full of traps, and another opens each test repository of section 4.4, all its changes and its last commit.

**Program test:** a repository configured with a hook, filters, a `textconv`, an external diff command, an `fsmonitor` program and one that fetches missing objects, that each leave a trace when run. No trace may appear. The same test first uses the real Git in an equal repository, where every trace must appear. On macOS and Linux, a false `git` in the path of the app must not run either.

The installed app also collects no telemetry and makes no network calls, except for the remote images the person asks to load (section 4.3). The core downloads them, in a single place. GPUI refuses requests when no HTTP client is set, so the app never sets one and the interface cannot reach the network by accident. A test on each system watches the connections of the app during the automated session, which does not load images. On Windows, the system itself opens the connections to shared folders, so the test watches the whole machine and not only the app. Because the app makes no calls on its own, it does not tell you when a new version is out: updates are handled by package managers such as Homebrew and winget, or by manual download. The General section of the settings shows the installed version. **[Proposed, for showing the version]**

## 6. Quality targets

The numbers are **proposed targets**. Phase 0 measured part of them on a throwaway prototype, see `phase-0.md`. Always measure them on the same reference machine: Apple M1, 8 cores, 16 GB.

| Measure | Target |
| --- | --- |
| Startup to a usable window, with no projects | Up to 1 s |
| Switching between projects already open | Up to 100 ms |
| Opening a file of up to 1 MB | Up to 150 ms |
| List of changes in a repository with 50,000 files | Up to 2 s, without freezing the interface |
| First search results across 50,000 files | Up to 500 ms |
| Go to file across 50,000 files, after each key | Up to 100 ms, once the file list is loaded |
| Full search across 50,000 files | Up to 3 s, without freezing the interface |
| Memory with 3 projects and 10 tabs | Up to 300 MB: footprint on macOS, PSS on Linux |
| Scrolling a 5 MB file or a diff of 5,000 lines | At most 2 of 90 frames over 25 ms, at 60 Hz |
| CPU with the app idle | Close to 0% |

The search targets use `rust-lang/rust` at the commit recorded in `phase-0.md` and the term `HashMap`: 65,717 files, 204 MB, 4,839 matching lines. Measure with a cold and a warm disk cache. The targets apply to the warm one. **[Proposed]** On December 24, 2026, the core measured up to 6.3 ms to the first results, up to 7.8 ms for each key in go to file, and about 2 s for a full search. On December 26, 2026, `packaging/bench.py` measured the real app, and the README has the results.

- **Large files [Proposed]:** over 5 MB, open without colors. Over 50 MB, warn before opening, with a button to open it anyway. Over 500 MB, say that it is too large and do not open it, because a file on the screen takes about six times its size in memory. A file that is already open and grows past 50 MB does not ask again. A binary file over 50 MB says that it is binary, if its first 8 KB show it.
- **Very long lines [Proposed]:** a minified file can be under 5 MB and still have a single huge line. It must open without freezing the interface. The editor shows no colors in lines over 10,000 bytes, and this is also what counts as a very long line. When the person turns wrapping on in the settings, it stays off for such a file, with a notice, even if the line comes after the file opened, because with wrapping on, resizing the window froze with a 3 MB line.
- **Large diffs [Proposed]:** over 5,000 changed lines, added and removed, show the summary and open the diff only after confirmation. The tab does not ask again until it closes, even if the file grows past 50 MB.
- **Watching the disk:** only the active project is watched, with its `.git` even when that is outside the project folder. The others update when they become active again. If the system refuses to watch the whole folder, such as when Linux reaches its watch limit, the app says so and updates when the window gets focus.

**Accessibility:** everything works from the keyboard, with visible focus, a minimum text contrast of 4.5:1 and support for the reduced motion option of the system. On macOS and Windows, a change of this option applies when the window becomes active again. The type of change never depends on color alone, and the `+` and `−` of the diff have the same contrast as the text. A test measures both themes: the text on every background where it shows, such as a changed word, a selected row or what a search found, and at least 3:1 for what shows the focus, which is a solid line. The colors are the ones of GPUI Kit, changed only where they have less than that. Screen reader support is not guaranteed.

## 7. Architecture

| Layer | Responsibility |
| --- | --- |
| Interface (GPUI) | Screens, tabs, shortcuts and presentation |
| Core functions | Typed boundary: list folder, read file, search content, get status, get commits, get diff |
| Core | Disk access, search, Git, diff computation, file watching and cache |

The core is a library crate that does not depend on GPUI, so it can be tested without opening a window. Slow work runs outside the interface thread.

### Components

Chosen in phase 0. The measurements are in `phase-0.md`.

| Need | Choice | What the code must take care of |
| --- | --- | --- |
| Interface | `gpui` and `gpui-kit`, with fixed versions | GPUI limits a window without focus to 30 frames per second by default |
| Git | `gix`, and a small reader in the core for the references of reftable repositories, which `gix` cannot read | Do not open a repository with `gix`, which follows paths written in `.git` and runs external programs. The core uses only its parts that read the index, the objects, the attributes and the conversions, with no filter program, checks each path before, and compares the files itself. It compares CRLF files by the hash of the converted content, and expands a sparse index |
| Code display | The editor from `gpui-kit`, read-only in a locked file | Very long lines, see section 6. In an allowed file, its Enter always adds LF, `set_value` clears the undo history, and its replace field has to stay off |
| Diff | `gix-imara-diff`, on the two versions that the core reads | It only compares texts, and chooses the lines like Git. The `blob-diff` feature of `gix` would also bring code that runs programs and writes temporary files |
| Diff display | The diff component from `gpui-kit` | The core computes the diff and sends it as a patch, so it matches the changed-line marks (C7). Right after opening a large diff, the wheel was ignored for about 0.3 s: find the cause |
| Symbols of a file | `tree-sitter`, with the grammars of `gpui-kit` | The queries are ours, in `symbols.rs`. Keep the version that `gpui-kit` uses, and a limit of time, because the file is not trusted |
| Project search | `regex`, on the folders and the text that the core already reads | The file list and the Git ignore rules are the ones of C5, and the lines are the ones on the screen. `ignore` and `grep-searcher` would bring their own rules and their own reading of UTF-16 |
| Markdown | The Markdown view from `gpui-kit` | Set its image and link handlers, so remote images load only after a click and the scheme rules of section 4.3 apply. Anchors and relative links are ours. Clean the SVG files outside the interface thread, because the first one loads every system font |
| Remote images | `ureq`, with `rustls` | Only in `remote.rs` of the core. Allow only `https`, set the limits of section 4.3, and keep no connection open. `native-tls` is smaller, but has no TLS 1.3 on macOS and needs OpenSSL on Linux |
| Watching the disk | `notify`, with the `EventKindMask::CORE` filter | Without the filter, Linux reports the app's own reads. When it returns `MaxFilesWatch`, update when the window gets focus |

### Packages

Decided on December 26, 2026. The scripts are in `packaging`, and each one runs on its own system. `packages.yml` builds the packages, installs them on clean systems and opens the app.

| System | Package | The `readtree` command | Signing |
| --- | --- | --- | --- |
| macOS | A zip with `Readtree.app`, for arm64 and x64 together | Inside the app. The Homebrew cask links it | Not notarized. macOS blocks it the first time, until the person allows it in System Settings |
| Windows | An installer made with Inno Setup, for one user and without administrator rights | The installer adds its folder to the `Path` of the user, and the uninstaller removes it | Not signed. SmartScreen shows a warning, and Smart App Control may block it |
| Linux | A deb and an rpm, for x64 and arm64, built on Ubuntu 24.04 | In `/usr/bin` | None |

- **Homebrew:** our own tap. The official casks [require passing Gatekeeper](https://docs.brew.sh/Acceptable-Casks), and 225 stars, 90 forks or 90 watchers [when the author submits](https://docs.brew.sh/Package-Acceptance-Policy).
- **winget:** the community repository, as `Allisson.Readtree`. Its [policies](https://github.com/microsoft/winget-pkgs/blob/master/doc/Policies.md) do not mention signing, and new packages with an installer that is not signed pass its automatic checks. A new package waits weeks for a person to accept it. Installing from a local file with `winget install --manifest` shows the SmartScreen warning, but an app of the community repository is marked as trusted and does not.
- **Linux:** the deb and the rpm are downloaded from the release, so they do not update by themselves. Homebrew and winget update the app on the other two systems.
- **Releases:** a version tag builds every package and leaves a draft release on GitHub. A person publishes it, and then copies the files for Homebrew and winget.
- **Signing later:** the free certificate of the [SignPath Foundation](https://signpath.org/terms) for Windows can be requested after the first version. Notarizing on macOS costs US$ 99 a year.
- **AppImage and Flatpak are out:** the first does not install the command, and the second isolates an app that has to open any folder.
- Every package has the licenses of the crates inside the app, which `packaging/notices.py` lists.
- On Windows, the C runtime is inside the executables, so nothing else has to be installed.

### Technical risks

- **Young framework:** GPUI is before 1.0 and [announces breaking changes](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md), and GPUI Kit reached 1.0 in December 2026. Fix both versions and update them on purpose, in a separate change.
- **Two suppliers:** GPUI comes from Zed, and the editor and the diff come from GPUI Kit, by Longbridge. Both use the Apache 2.0 license, which allows a fork if one of them stops.
- **Not tested yet:** a real Linux desktop, with or without an NVIDIA card. In phase 0, Linux ran only in a container, which draws on the CPU. Windows was smooth on one notebook, except when resizing the window.
- **Recent Rust:** GPUI Kit requires Rust 1.100 or later.
- **Untrusted repository:** file names, Markdown and Git configuration are external input. The core validates paths, and the interface never runs content from the project.

## 8. Interface

The prototype is the reference for behavior. Visuals and wording can still change. Its source is in `docs/prototype`, copied on December 24, 2026 from a Claude design artifact. It needs the runtime of that artifact (`support.js`), which is not in the repository, so the files do not open by themselves. [Pictures of every screen](prototype/README.md) are next to the source.

- **Project sidebar:** one icon per project, with the number of changed files (for inactive projects, the number from their last update, which is the one when the app opens if the project has not been on the screen since), the open project button and, at the bottom, the settings. The icon is the first letter of the name, on a color that no other open project has while there are up to six. A file that is both staged and unstaged counts once, no number shows without changes, and above 99 it shows "99+". The name shows on hover and on focus, with the exact number. Ctrl+1 to Ctrl+9 follow the order of the sidebar.
- **Look [Proposed]:** the content is a sheet with round corners above a blue-gray ground, where the bars and the side panel are. The blue and the lines of the file tree come from the icon of the app. A file has an icon for its type, whose color only helps the shape. A result of the search stays marked in the file that it opens. The keyboard shows where it is on the selected row of a list, or around the list without one. Without an open project, the mark of the app shows next to the recent ones when the window is at least 900 px wide.
- **Top bar:** current project, whose name opens a menu to open another one or close it, the branch, go to file, text size and theme. It takes the place of the title bar of the system, so an empty part of it moves the window, and two clicks there do what the system does with a title bar. On Windows and Linux it has the buttons of the window too. If a Linux desktop insists on its own title bar, both show.
- **Side panel:** switches between Files, Changes, Search and History, and can be hidden.
- **Main area:** tabs, file path, actions for the type of content, and the content itself.
- **Footer:** diff summary, notices and "Read-only", which is the button to allow the editing of the file (E1).
- **Themes:** light and dark. Follows the system by default.
- **Notices in the main area:** folder not found, large file, binary file, file without permission, unsupported encoding and no open file each have a message. All of them offer a clear action, except the binary file and the unsupported encoding.
- **Names of the buttons [Proposed]:** decided on December 30, 2026, for phase 9 of the roadmap. History and View version, next to the path of a file, show their icon and their name. In a window without room for both, only the icons stay, with the name in the hint, before the path is cut.
- **A button that is on [Proposed]:** decided on December 30, 2026, for phase 9 of the roadmap. Blame, while it is on, has a border with a contrast of at least 3:1 with what is around it, in both themes. In version 0.12.0 only its background changes, with 1.23:1 in the light theme and 1.14:1 in the dark one, measured in the pictures of the README.
- **No open file [Proposed]:** decided on December 30, 2026, for phase 9 of the roadmap. The screen offers, as buttons with their shortcuts, going to a file and searching in the project, and showing the side panel when it is hidden. It speaks of the tree only when the tree is on the screen.
- **Icon:** three folders, each inside the one before, in the accent color of the app. The source is `assets/icon.svg`. `assets/icon.icns` and `assets/icon.ico` are made from it and have to be made again when it changes.
- **Languages:** English and Brazilian Portuguese. In the settings, each one has its own name, whatever the language on the screen. The terminal command, the installer of Windows and the messages that come from the system do not follow the choice.

### Prototype screens

| Screen | What it shows | Requirements |
| --- | --- | --- |
| Code | Tree, tabs, colors and changed-line marks | C1, C2, C3, C7 |
| Markdown in the reading view | Rendered document and switch to source | D1, D2, D3 |
| Go to file | Search by name in the open projects | C5 |
| Search the whole project | Results by file and find in the open file | C4, C8 |
| Unified diff | Staged and unstaged changes | G2, G3, G4, G5 |
| Side-by-side diff, dark theme | The same diff in two columns | G5 |
| File in conflict | Its own group in the list and conflict lines marked | G3, G4 |
| Folder without Git | Normal reading and an explanation in Changes | P3 |
| No open project | Main action and recent projects | P1, P6 |
| Open project | Recent projects and, in the app, the system picker | P1, P6 |
| Folder not found | Try again or remove from the sidebar | P5 |
| Large file | Warning before opening | Section 6 |
| Settings: appearance | Theme, fonts and spacing, with a preview | S2, S4, S5, S6 |
| Settings: general | Language and app startup | S3 |
| Settings: reading and diff | How code, documents and diffs open | S2, S6 |
| Settings: shortcuts | List for reference | Section 8 |
| Remote images in Markdown | Blocked images and the button that loads them | Section 4.3 |
| File without permission | Explanation and try again | C6 |
| Unsupported encoding | Which encodings work | C6 |
| Git LFS content not downloaded | The pointer, with a notice | Section 4.4 |
| Very long line, wrapping off | Notice that wrapping does not apply | Section 6 |
| Could not compare | File with an external filter, and a file whose type changed in the list | G3, G4 |
| Very large diff | Summary before opening | Section 6 |
| Deleted file in an open tab | Last content read, with a notice | C9 |
| Search with too many results | The limit and the skipped files | C8 |

The prototype does not simulate automatic updates when the disk changes (C9, G6) or session restore (P5). In the settings, changing the language and the startup option only marks the choice. Choices are lost on reload.

Where the prototype and this document differ, this document applies. The sample project `atlas` has the special files, and its limit of 2,000 results is simulated.

### Proposed shortcuts

On macOS, Ctrl becomes Cmd, except when switching tabs, and when going back and forward.

| Shortcut | Action |
| --- | --- |
| Ctrl+P | Go to file |
| Ctrl+F | Find in file |
| Ctrl+Shift+F | Search in project |
| Ctrl+1 to Ctrl+9 | Go to project |
| Ctrl+Tab | Next tab |
| Ctrl+Shift+Tab | Previous tab |
| F7 | Next change in the diff |
| Shift+F7 | Previous change in the diff |
| Ctrl+W | Close tab |
| Ctrl+E | Allow the editing of the file, or lock it again |
| Ctrl+S | Save an allowed file |
| Alt+Left, or Ctrl+- on macOS | Go back (N2) |
| Alt+Right, or Ctrl+Shift+- on macOS | Go forward (N2) |
| Ctrl+Shift+C | Copy the path of the file (N3) |
| Ctrl+Shift+L | Copy the path with the line (N3) |
| Ctrl+B | Show or hide side panel |
| Ctrl+O | Open project |
| Ctrl+, | Settings |
| Cmd+Q | Quit, only on macOS |

Tab goes through every button and panel. The divider of the side panel comes before the Files and Search tabs, and the left and right arrows move it. The row of file tabs is one stop, and the arrows move inside it. So are the Reading and Source buttons, which come before the document. The button that closes a tab is only for the mouse, because Ctrl+W does the same.

In the prototype, Ctrl+P, Ctrl+F, Ctrl+Shift+F, Ctrl+, and Esc work, with the focus inside the screen.

## 9. Open decisions

| Decision | Options | Recommendation | Deadline |
| --- | --- | --- | --- |
| Performance targets | Values in section 6 | Adjust with measurements of the real app | End of phase 1 |

### Why the sidebar

Decided on December 23, 2026. Options B and C were removed from the prototype, and the comparison stays here as a record.

| Criterion | A: sidebar | B: tabs at the top | C: single tree |
| --- | --- | --- | --- |
| Separate context per project | Yes | Yes | No: tabs from all projects are mixed |
| Project name always visible | Only the current one | All of them | All of them |
| Many open projects | Scrolls vertically | Gets cramped | The tree gets long |
| Space used | 64 px wide | None extra | None extra |

The sidebar clearly separates projects from files and meets the independent context requirement. The cost is that only the current project's name is visible. For that reason, each icon shows the full name on hover and on focus.

## 10. Out of scope

Creating, renaming, moving or deleting files, editing beyond section 4.10 (such as completion, formatting or several files at once), terminal, debugger, language server, plugins, builds, running tasks or code, dependency management, text replacement and any Git write operation.

A new feature is only accepted if it directly helps to browse code, read documentation or inspect changes. Section 4.10 is the only exception.
