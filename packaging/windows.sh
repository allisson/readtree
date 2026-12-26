#!/bin/sh
# Makes the installer in target/packages. Run it in Git Bash, with Inno Setup 6 installed.
# The installer is not signed (docs/spec.md, section 7).
set -eu
cd "$(dirname "$0")/.."
version=$(cargo pkgid -p readtree | sed 's/.*[#@]//')
mkdir -p target/packages
cargo build --release --locked -p readtree
python packaging/notices.py x86_64-pc-windows-msvc > target/packages/THIRD-PARTY.txt
# With one slash, Git Bash would take the option for a path.
"/c/Program Files (x86)/Inno Setup 6/ISCC.exe" //Q "//DVersion=$version" packaging/windows.iss
