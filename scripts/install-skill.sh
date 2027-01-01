#!/bin/sh
# Lets an AI agent (Claude Code and others that read the SKILL.md format) use Theta: copies skills/theta, a folder of text files, to
# where the agent looks for skills, and writes beside them where Theta's programs are.
#
#   scripts/install-skill.sh [--to DIR] [--bin DIR]
#     --to DIR    the agent's folder of skills (default ~/.claude/skills: Claude Code, for every project)
#     --bin DIR   the folder with theta and theta-website (default: the build in this checkout, the tuned one first)
#
# Nothing else is written, nothing is started and nothing is sent. Run it again after an update. To take it away, delete DIR/theta.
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
if [ -e "$SKILL" ] && ! grep -q '^name: theta$' "$SKILL/SKILL.md" 2>/dev/null; then
  echo "install-skill.sh: $SKILL is there and is not this skill; move it away first" >&2; exit 1
fi
mkdir -p "$SKILL/references"
cp "$ROOT/skills/theta/SKILL.md" "$SKILL/"
cp "$ROOT"/skills/theta/references/*.md "$SKILL/references/"
printf '%s\n' "$BIN" > "$SKILL/programs.txt"
echo "the skill is in $SKILL and uses the programs in $BIN"
