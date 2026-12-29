# Edit only a file that the person allowed

Readtree promised to never write in a project. That promise is what makes it safe to open any folder, but it also sends the person to another program to fix one word found while reading. We decided that every file still opens locked, and that the person can allow the editing of one file, in its tab, and save it with a shortcut. The promise becomes: the app writes only in the file that you allowed, and only when you save it. The behavior is in `docs/spec.md`, section 4.10.

## Considered Options

- **Keep the app read-only, with a button that opens the file in another editor.** It keeps the old promise about writing, but the app would start other programs, which section 5 of the spec also refuses.
- **Allow a whole project, or the whole app.** Fewer steps, but a key pressed by accident could then change any file.
- **Turn editing on in the settings first.** It is a second lock for the same risk, because each file already has its own.
- **Save while the person types.** Then a write would not be an explicit act.
- **Write another file and rename it over the original**, as the app does with its settings. A crash never leaves half a file, but another file appears in the project for a moment, and the owner, the access rules and the hard links of the original can be lost.

## Consequences

- The app writes in the file itself, so a power cut in the middle of a save can leave it incomplete.
- The change comes before 1.0, so that no stable version makes a promise that a later one breaks.
- The core gets its first function that writes in a project. It is alone in its own file, so that the boundary test still refuses a write anywhere else.
