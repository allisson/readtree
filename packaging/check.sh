#!/bin/sh
# Checks an installed Readtree: the command reports a wrong path and opens a project in the app.
#
#     packaging/check.sh readtree
#
# It opens a window, with settings of its own, and leaves it open for whoever wants to look.
set -eu
command=$1
home=$(mktemp -d)
mkdir "$home/readtree-check"
export HOME="$home" XDG_CONFIG_HOME="$home" APPDATA="$home"
cd "$home/readtree-check"

if "$command" missing 2> "$home/error.txt"; then
    echo "it accepted a path that does not exist"
    exit 1
fi
grep '^readtree: missing: ' "$home/error.txt"

"$command" .
# The app writes the session after it opens the project, so it is there only if the window opened.
for _ in $(seq 60); do
    session=$(find "$home" -name session.txt)
    if [ -n "$session" ] && grep '^current = .*readtree-check' "$session"; then exit 0; fi
    sleep 0.5
done
echo "the app did not open the project"
exit 1
