#!/bin/sh
# Lets an AI agent (Claude Code and others that read the SKILL.md format) use Theta: copies skills/theta, a folder of text files, to
# where the agent looks for skills, and writes beside them where Theta's programs are.
#
#   scripts/install-skill.sh [--to DIR] [--bin DIR]
#     --to DIR    the agent's folder of skills (default ~/.claude/skills: Claude Code, for every project)
#     --bin DIR   the folder with theta and theta-website (default: the build in this checkout, the tuned one first)
#
# Nothing else is written, nothing is started and nothing is sent. Run it again after an update: a copy this script made and nobody
# changed is replaced. Anything else in DIR/theta (another skill of that name, your own changes) is never written over: asked in a
# terminal, it is moved to DIR-kept; else the script stops. To take the skill away, delete DIR/theta.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
TO=$HOME/.claude/skills; BIN=
while [ $# -gt 0 ]; do
  case $1 in
    --to) [ $# -ge 2 ] || { echo "install-skill.sh: --to needs a folder" >&2; exit 2; }; TO=$2; shift ;;
    --bin) [ $# -ge 2 ] || { echo "install-skill.sh: --bin needs a folder" >&2; exit 2; }; BIN=$2; shift ;;
    -h|--help) sed -n '2,/^set -eu/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "install-skill.sh: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

if [ -z "$BIN" ]; then
  for d in "$ROOT/target-native/release" "${CARGO_TARGET_DIR:-$ROOT/target}/release"; do [ -x "$d/theta" ] && { BIN=$d; break; }; done
fi
[ -n "$BIN" ] && [ -x "$BIN/theta" ] || { echo "install-skill.sh: no theta in ${BIN:-target/release}: build it first (scripts/setup.sh), or name its folder with --bin" >&2; exit 1; }
BIN=$(cd "$BIN" && pwd)

SKILL=$TO/theta
# sums DIR: a checksum of every file in a copy, but for the list of them itself.
sums() { (cd "$1" && find . -type f ! -name checksums.txt | LC_ALL=C sort | while IFS= read -r f; do cksum "$f"; done); }
if [ -e "$SKILL" ] && ! { [ -f "$SKILL/checksums.txt" ] && [ "$(sums "$SKILL")" = "$(cat "$SKILL/checksums.txt")" ]; }; then
  echo "install-skill.sh: $SKILL is another skill, or a copy of this one that was changed" >&2
  n=1; while [ -e "$TO-kept/theta-$n" ]; do n=$((n + 1)); done
  answer=n
  if [ -t 0 ]; then printf 'Move it to %s and go on? [y/N] ' "$TO-kept/theta-$n" >&2; read -r answer || answer=n; fi
  case $answer in
    y|Y|yes|Yes) mkdir -p "$TO-kept"; mv "$SKILL" "$TO-kept/theta-$n" ;;
    *) echo "install-skill.sh: nothing was written; move it away yourself, then run this again" >&2; exit 1 ;;
  esac
fi
rm -rf "$SKILL"
mkdir -p "$SKILL/references"
cp "$ROOT/skills/theta/SKILL.md" "$SKILL/"
cp "$ROOT"/skills/theta/references/*.md "$SKILL/references/"
printf '%s\n' "$BIN" > "$SKILL/programs.txt"
sums "$SKILL" > "$SKILL/checksums.txt"
echo "the skill is in $SKILL and uses the programs in $BIN"
