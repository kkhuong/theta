#!/usr/bin/env bash
# Every test a .config/nextest.toml override names as `package(P) & binary(B) & test(T)` exists: crates/P/tests/B.rs
# defines `fn T`. A filter that names no test matches nothing and nextest says nothing (2026-12-22: the mem-heavy
# group named theta-api's runout_menus, a theta-postflop test, so that 1.5 GB+ test ran outside the group).
# scripts/test-mac.sh runs it first. Exit 1 on a filter that names a missing test.
set -uo pipefail
THETA=$(cd "$(dirname "$0")/.." && pwd)
cfg=${1:-$THETA/.config/nextest.toml}
rc=0; n=0
while read -r p b t; do
  n=$((n + 1))
  f="$THETA/crates/$p/tests/$b.rs"
  if [ ! -f "$f" ] || ! grep -qE "fn $t\(" "$f"; then
    echo "nextest.toml: package($p) & binary($b) & test($t): no fn $t in crates/$p/tests/$b.rs"; rc=1
  fi
done < <(grep -oE 'package\([a-z0-9_-]+\) & binary\([a-z0-9_]+\) & test\([A-Za-z0-9_]+\)' "$cfg" \
  | sed -E 's/package\(([^)]*)\) & binary\(([^)]*)\) & test\(([^)]*)\)/\1 \2 \3/')
[ $rc = 0 ] && echo "nextest.toml: the $n package/binary/test filters name tests that exist"
exit $rc
