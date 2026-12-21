#!/bin/sh
# Fails when the usage docs miss something the program offers (CLAUDE.md, "Documentation"):
# every operation (`theta ops`) must appear in docs/USAGE.md and docs/operations.md, and every
# `theta` subcommand in docs/USAGE.md.
#   scripts/check-docs.sh [path/to/theta]        (default: target/release/theta)
set -e
cd "$(dirname "$0")/.."
bin=${1:-target/release/theta}
[ -x "$bin" ] || { echo "build first: cargo build --release (no $bin)"; exit 2; }
missing=0
for op in $("$bin" ops --json | tr ',' '\n' | sed -n 's/.*"name": *"\([a-z_0-9]*\)".*/\1/p'); do
  grep -q "\`$op\`" docs/USAGE.md || { echo "docs/USAGE.md does not mention operation $op"; missing=1; }
  grep -q "$op" docs/operations.md || { echo "docs/operations.md does not list operation $op (regenerate: theta ops --markdown)"; missing=1; }
done
for cmd in $("$bin" --help | sed -n '/^Commands:/,/^$/p' | awk 'NR>1 && $1!="" {print $1}'); do
  [ "$cmd" = help ] && continue
  grep -q "theta $cmd" docs/USAGE.md || { echo "docs/USAGE.md does not show the command: theta $cmd"; missing=1; }
done
[ $missing = 0 ] && echo "docs cover every operation and command"
exit $missing
