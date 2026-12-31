"""Takes the pictures of the README from the real app, with an invented project. It opens windows on the screen.

    cargo build -p readtree --all-features && python3 packaging/pictures.py

It needs `git` and `cwebp`, and runs on macOS, because the README shows the window of one system only.
"""

import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP = ROOT / "target/debug/readtree-app"
IMAGES = ROOT / "docs/images"
SETTINGS = "Library/Application Support/readtree/settings.txt"

README = """# Tideline

Tide tables for small harbors, computed on your own machine.

## Quick start

```sh
tideline today --harbor paraty
```

The first run reads the [station list](docs/stations.md) and keeps it in memory.

## Harbors

| Harbor | Station | High tide | Range |
| --- | --- | --- | --- |
| Paraty | `BR-118` | 05:42 | 1.1 m |
| Recife | `BR-042` | 04:16 | 2.3 m |
| Fortaleza | `BR-031` | 05:03 | 2.9 m |

## How it works

1. Read the constants of the station.
2. Add one wave for each constant.
3. Report the peaks as **high** and **low** tides.

> Not for navigation. Always check the official tables.
"""
STATIONS = "# Stations\n\n- Paraty\n- Recife\n- Fortaleza\n"
MAIN = """mod harbor;
mod tide;

use harbor::Harbor;

fn main() {
    let name = std::env::args().nth(1).unwrap_or("paraty".into());
    match Harbor::find(&name) {
        Some(harbor) => print!("{}", tide::table(&harbor)),
        None => eprintln!("There is no harbor called {name}"),
    }
}
"""
HARBOR = """pub struct Harbor {
    pub name: &'static str,
    pub station: &'static str,
    /// The mean height of the tide, in meters.
    pub mean: f64,
}

const HARBORS: [Harbor; 3] = [
    Harbor { name: "paraty", station: "BR-118", mean: 0.69 },
    Harbor { name: "recife", station: "BR-042", mean: 1.24 },
    Harbor { name: "fortaleza", station: "BR-031", mean: 1.55 },
];

impl Harbor {
    pub fn find(name: &str) -> Option<&'static Harbor> {
        HARBORS.iter().find(|harbor| harbor.name == name)
    }
}
"""
TIDE = """use crate::harbor::Harbor;

/// One wave of the tide: its height in meters and its speed in degrees per hour.
pub struct Wave {
    pub height: f64,
    pub speed: f64,
    pub phase: f64,
}

/// The height of the tide at one hour of the day.
pub fn height(harbor: &Harbor, waves: &[Wave], hour: f64) -> f64 {
    let mut total = harbor.mean;
    for wave in waves {
        total += wave.height * (wave.speed * hour - wave.phase).cos();
    }
    total
}

/// The text with the height of each hour.
pub fn table(harbor: &Harbor) -> String {
    let mut text = format!("{}\\n", harbor.name);
    for hour in 0..24 {
        let height = height(harbor, &[], hour as f64);
        text += &format!("{hour:02}:00  {height:.1} m\\n");
    }
    text
}
"""
TIDE_NEW = TIDE.replace(
    """    let mut total = harbor.mean;
    for wave in waves {
        total += wave.height * (wave.speed * hour - wave.phase).cos();
    }
    total
""",
    """    let waves = waves.iter().map(|wave| {
        let angle = wave.speed * hour - wave.phase;
        wave.height * angle.to_radians().cos()
    });
    harbor.mean + waves.sum::<f64>()
""",
).replace("{height:.1} m", "{height:.2} m")
# The file as each commit left it, from the newest to the oldest.
TIDE_HEIGHT = TIDE.split("\n/// The text with")[0]
TIDE_PLAIN = "".join(line for line in TIDE_HEIGHT.splitlines(True) if not line.startswith("///"))
TIDE_FIRST = TIDE_PLAIN.replace(
    """    let mut total = harbor.mean;
    for wave in waves {
        total += wave.height * (wave.speed * hour - wave.phase).cos();
    }
    total
""",
    "    harbor.mean\n",
)


def make_project(folder):
    def write(path, text):
        (folder / path).parent.mkdir(parents=True, exist_ok=True)
        (folder / path).write_text(text)

    def git(*args, code=0):
        settings = {"GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null"}
        command = ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args]
        settings |= who
        result = subprocess.run(command, cwd=folder, env=os.environ | settings, capture_output=True)
        assert result.returncode == code, result

    who = {}

    def commit(day, name, message):
        date = f"2026-{day}T10:00:00+0000"
        who.update(GIT_AUTHOR_NAME=name, GIT_AUTHOR_DATE=date, GIT_COMMITTER_DATE=date)
        git("add", ".")
        git("commit", "-qm", message)

    write("README.md", README)
    write("docs/stations.md", STATIONS)
    write("Cargo.toml", '[package]\nname = "tideline"\nversion = "0.3.0"\nedition = "2024"\n')
    write("src/main.rs", MAIN)
    write("src/harbor.rs", HARBOR)
    write("src/tide.rs", TIDE_FIRST)
    git("init", "-q", "-b", "main")
    commit("11-03", "Marina Prado", "Start with three harbors")
    write("src/tide.rs", TIDE_PLAIN)
    commit("11-09", "Theo Lind", "Add one wave for each constant")
    write("src/tide.rs", TIDE_HEIGHT)
    commit("11-17", "Ana Duarte", "Explain the units of a wave")
    write("src/tide.rs", TIDE)
    commit("11-24", "Marina Prado", "Print the height of each hour")
    git("switch", "-qc", "station")
    write("src/harbor.rs", HARBOR.replace("mean: 1.24", "mean: 1.27"))
    commit("12-01", "Ana Duarte", "Read the new station of Recife")
    git("switch", "-q", "main")
    write("src/harbor.rs", HARBOR.replace("mean: 1.24", "mean: 1.21"))
    commit("12-04", "Theo Lind", "Correct the mean tide of Recife")
    git("switch", "-qc", "radians")

    def conflict():
        commit("12-10", "Theo Lind", "Use radians for the angle")
        git("merge", "station", code=1)

    write("src/tide.rs", TIDE_NEW)
    write("docs/waves.md", "# Waves\n")
    write("Cargo.toml", (folder / "Cargo.toml").read_text().replace("0.3.0", "0.4.0"))
    git("add", "Cargo.toml")
    return conflict


def take(theme):
    with tempfile.TemporaryDirectory() as temp:
        home, project = Path(temp).resolve() / "home", Path(temp).resolve() / "tideline"
        settings = home / SETTINGS
        settings.parent.mkdir(parents=True)
        settings.write_text(f"language = en\ntheme = {theme}\n")
        conflict = make_project(project)
        driver = {"HOME": str(home), "GPUI_KIT_DRIVER": "stdin", "GPUI_KIT_DRIVER_SIZE": "1100x700"}
        app = subprocess.Popen(
            [APP, project], env=os.environ | driver, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
        )

        def tell(line):
            print(line, file=app.stdin, flush=True)
            reply = json.loads(app.stdout.readline())
            assert reply["ok"], (line, reply)
            return reply

        def until(line):
            for _ in range(100):
                if tell(f"find {line}")["elements"]:
                    return
                time.sleep(0.1)
            raise AssertionError(line)

        def picture(name):
            tell("wait 700")
            png = Path(temp) / "picture.png"
            tell(f"screenshot {png}")
            output = IMAGES / f"{name}-{theme}.webp"
            subprocess.run(["cwebp", "-quiet", "-q", "85", "-m", "6", png, "-o", output], check=True)

        try:
            until("role:treeitem label:README.md")
            tell("click role:treeitem label:README.md")
            picture("reading")
            tell("key cmd-shift-f")
            tell(r"type 'fn \w+'")
            # The second option after the term makes it a regular expression.
            tell("key tab tab space")
            until("role:listitem")
            # After the third option and the field of the files.
            tell("key tab tab tab down down down enter")
            picture("search")
            tell("click role:button label:Blame")
            until("id:line-commit")
            # The first commit has nothing before it, so its Blame before button is off.
            tell("key up")
            picture("blame")
            tell("click role:button label:Blame")
            # A new line above the last field of the struct. Closing the tab discards it.
            tell("key cmd-e")
            until("role:button label:Editing")
            tell("key up up up up end enter")
            tell("type '/// In degrees.'")
            picture("edit")
            tell("key cmd-w")
            until("role:button label:Discard")
            tell("click role:button label:Discard")
            # The dialog gives the keyboard back when it is gone.
            tell("wait 700")
            tell("click role:tab label:History")
            until("role:listitem")
            # The commits come after the field that finds one, then the message, its hash and the files.
            tell("click role:textinput label:'Find by message, author or hash'")
            tell("type wave")
            tell("wait 700")
            tell("key tab down down")
            tell("wait 700")
            tell("key tab tab tab down enter")
            until("role:group label:'5 lines added, 1 removed'")
            picture("history")
            tell("click role:tab label:Changes")
            until("role:listitem")
            tell("key tab down down enter")
            picture("diff")
            conflict()
            tell("wait 1500")
            tell("key down enter")
            tell("wait 700")
            text = tell("find role:multilinetextinput")["elements"][0]["value"]
            assert "<<<<<<< HEAD" in text, text
            picture("conflict")
        finally:
            app.kill()
            app.wait()


if __name__ == "__main__":
    IMAGES.mkdir(parents=True, exist_ok=True)
    for theme in ("light", "dark"):
        take(theme)
        print(theme, flush=True)
