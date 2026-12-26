"""Prints the licenses of the crates that are inside the app for one target, for the packages.

    python3 packaging/notices.py aarch64-apple-darwin > THIRD-PARTY.txt
"""

import json
import subprocess
import sys
from pathlib import Path

NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")


def crates(target):
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target]
    data = json.loads(subprocess.check_output(command))
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    packages = {p["id"]: p for p in data["packages"]}
    todo = [i for i, p in packages.items() if p["name"] == "readtree"]
    found = set()
    while todo:
        crate = todo.pop()
        if crate in found:
            continue
        found.add(crate)
        for dep in nodes[crate]["deps"]:
            # Only a normal dependency goes in the app. The others build it or test it.
            if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                todo.append(dep["pkg"])
    others = [packages[i] for i in found if packages[i]["source"]]
    return sorted(others, key=lambda p: (p["name"], p["version"]))


def main(target):
    texts = {}
    found = crates(target)
    assert found, "no crate found"
    print("Readtree includes the crates below. The license texts come after the list.")
    print("A crate without a number publishes no text of its own: its license is the one named.\n")
    for p in found:
        assert p["license"] or p["license_file"], f"{p['name']} has no license"
        numbers = []
        for path in sorted(Path(p["manifest_path"]).parent.rglob("*")):
            if path.name.upper().startswith(NAMES) and path.suffix != ".rs" and path.is_file():
                text = path.read_text("utf-8", "replace").strip()
                numbers.append(texts.setdefault(text, len(texts) + 1))
        print(f"{p['name']} {p['version']}: {p['license']} {sorted(set(numbers)) or ''}".rstrip())
        authors = ", ".join(a.split(" <")[0] for a in p["authors"])
        print("    " + "; ".join(filter(None, [p["repository"], authors])))
    for text, number in texts.items():
        print(f"\n{'=' * 80}\n[{number}]\n\n{text}")


sys.stdout.reconfigure(encoding="utf-8", newline="\n")
main(sys.argv[1])
