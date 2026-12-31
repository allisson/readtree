"""Measures the real app for `docs/benchmarks.md`. It opens windows on the screen.

    cargo build --release -p readtree --features gpui-kit/driver-in-release
    python3 packaging/bench.py path/to/rust

It runs on macOS. The folder is `rust-lang/rust` at the commit in `docs/phase-0.md`. Each time goes from the
start of the app, or from the typed term, until the window has the answer, and each run is a new app with a new home folder.
It adds a file to the folder and removes it at the end. Do not type or click while it runs: the windows take the focus.
"""

import json
import os
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

APP = Path(__file__).resolve().parent.parent / "target/release/readtree-app"
SETTINGS = "Library/Application Support/readtree/settings.txt"
# The results come in the order of the tree, so what is only in the last file shows after all the others were read.
LAST = "zzz.rs"
WORD = "readtreelastfile"
FILES = 'role:textinput label:"Only in files with these words in the path"'
RUNS = 5


class App:
    def __init__(self, home, *folders):
        settings = Path(home) / SETTINGS
        settings.parent.mkdir(parents=True)
        settings.write_text("language = en\n")
        # In the background, the window keeps fewer pictures of itself, and the app seems to use 20 MB less.
        driver = {"HOME": home, "GPUI_KIT_DRIVER": "stdin", "GPUI_KIT_DRIVER_FOREGROUND": "1"}
        self.start = time.perf_counter()
        self.process = subprocess.Popen(
            [APP, *folders], env=os.environ | driver, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
        )

    def tell(self, line):
        print(line, file=self.process.stdin, flush=True)
        reply = json.loads(self.process.stdout.readline())
        assert reply["ok"], (line, reply)
        return reply

    def until(self, line, since, text=""):
        """The milliseconds from `since` until the window has the element, with the text in its label."""
        while time.perf_counter() - since < 10:
            if any(text in found["label"] for found in self.tell(f"find {line}")["elements"]):
                return (time.perf_counter() - since) * 1000
            time.sleep(0.01)  # Each look draws the window, so without a pause they would slow the app down.
        raise AssertionError(line)

    def memory(self):
        text = subprocess.run(["footprint", str(self.process.pid)], capture_output=True, text=True).stdout
        return float(re.search(r"Footprint: ([\d.]+) MB", text)[1])

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.kill()
        self.process.wait()


def measure(folder):
    values = {}
    with tempfile.TemporaryDirectory() as home, App(home) as app:
        values["start, ms"] = app.until('role:button label:"Open project"', app.start)
        time.sleep(1)
        values["empty, MB"] = app.memory()
    with tempfile.TemporaryDirectory() as home, App(home, folder) as app:
        app.until("role:treeitem", app.start)
        app.tell("click role:tab label:Changes")
        values["start to changes, ms"] = app.until("role:listitem", app.start)
        app.tell("key cmd-shift-f")
        since = time.perf_counter()
        app.tell("type BTreeMap")
        values["first results, ms"] = app.until("role:listitem", since, "BTreeMap")
        time.sleep(3)
        app.tell("key cmd-a")
        since = time.perf_counter()
        app.tell(f"type {WORD}")
        values["full search, ms"] = app.until("role:listitem", since, WORD)
        time.sleep(1)
        values["after search, MB"] = app.memory()
        # The same two searches, only in some files.
        app.tell(f"click {FILES}")
        app.tell("type .rs")
        app.tell("key cmd-shift-f")
        app.tell("key cmd-a")
        since = time.perf_counter()
        app.tell("type BTreeMap")
        values["first results in .rs, ms"] = app.until("role:listitem", since, "BTreeMap")
        time.sleep(3)
        app.tell("key cmd-a")
        since = time.perf_counter()
        app.tell(f"type {WORD}")
        values["full search in .rs, ms"] = app.until("role:listitem", since, WORD)
    return values


if __name__ == "__main__":
    folder = str(Path(sys.argv[1]).resolve())
    last = Path(folder) / LAST
    last.write_text(WORD)
    try:
        measure(folder)  # Fills the disk cache.
        runs = [measure(folder) for _ in range(RUNS)]
    finally:
        last.unlink()
    for name in runs[0]:
        values = [run[name] for run in runs]
        print(f"{name}: median {statistics.median(values):.0f}, worst {max(values):.0f}", flush=True)
