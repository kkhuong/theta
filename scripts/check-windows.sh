#!/bin/bash
# Finds in the source what works on macOS and Linux and fails on Windows (paths as text, open files, clocks, system
# texts, encodings, file names), before a CI round of half an hour does: about two seconds. Group 10 of
# scripts/check-arch.sh, so pre-ci, test-affected, integrate and CI's lint run it; scripts/wine-tests.sh runs the tests.
#
#   scripts/check-windows.sh              one line per finding, exit 1 when there is any
#   scripts/check-windows.sh --rules      the rules, and what to do instead
#   scripts/check-windows.sh --allowed    the lines a `windows: REASON` comment allows, with the reasons
#   scripts/check-windows.sh --self-test  the rules on their own examples
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
PY=$(for p in snake python3 python; do "$p" -c '' 2> /dev/null && { echo "$p"; break; }; done)
[ -n "$PY" ] || { echo "check-windows.sh: needs Python (snake, python3 or python)" >&2; exit 2; }
exec "$PY" "$HERE/check_windows.py" "$@"
