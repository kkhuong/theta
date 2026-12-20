#!/usr/bin/env bash
# Test only what a branch changed: the changed crates and every crate that depends on them.
#
#   scripts/test-affected.sh [BASE] [-- extra nextest args]     (BASE defaults to main)
#
# Changed = committed since BASE (merge base) plus uncommitted and untracked files under theta/. Each changed
# crates/<dir>/ selects its package and every workspace package that depends on it (only those are built); doctests run
# for the changed packages. A change outside crates/ that can affect any build (Cargo.toml, Cargo.lock, .config/,
# rust-toolchain, build scripts' shared inputs) runs the whole suite. Docs, results and scripts only: nothing to
# test (check-docs and check-arch --strict still run).
# For work in progress during a phase. Merge with scripts/integrate.sh --queue BRANCH (gates at the diff's tier).
# Uses the CARGO_TARGET_DIR you set (scripts/slot.sh env SLOT). Waits first while a timing run holds the benchmark
# lock (scripts/bench.sh wait: any holder in the night window 22:00-08:00, by day only a BENCH_ANYTIME timing run).
set -euo pipefail

base=main; extra=()
while [ $# -gt 0 ]; do
  case "$1" in --) shift; extra=("$@"); break ;; *) base=$1; shift ;; esac
done
THETA=$(cd "$(dirname "$0")/.." && pwd)
cd "$THETA"
mb=$(git merge-base "$base" HEAD)
files=$( { git diff --name-only "$mb" -- . ; git diff --name-only HEAD -- . ; git ls-files --others --exclude-standard -- . ; } \
         | sed "s|^theta/||" | sort -u )
[ -n "$files" ] || { echo "nothing changed since $base"; exit 0; }

full=0; pkgs=()
while read -r f; do
  case "$f" in
    Cargo.toml|Cargo.lock|.config/*|rust-toolchain*|.cargo/*) full=1 ;;
    crates/*/*)
      dir=${f#crates/}; dir=${dir%%/*}
      [ -f "crates/$dir/Cargo.toml" ] || continue
      # not a workspace member (desktop, tracker): look in `members` only; `exclude` names them too (2026-12-20: a
      # change to theta-desktop's tauri.conf.json asked cargo for the package theta-desktop and failed the gate)
      sed -n '/^members = \[/,/^\]/p' Cargo.toml | grep -q "\"crates/$dir\"" || continue
      name=$(sed -n 's/^name = "\(.*\)"/\1/p' "crates/$dir/Cargo.toml" | head -1)
      case " ${pkgs[*]-} " in *" $name "*) ;; *) pkgs+=("$name") ;; esac ;;
  esac
done <<< "$files"

[ -z "$files" ] || "$THETA/scripts/bench.sh" wait
nx=(cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast)
if [ $full = 1 ]; then
  echo "workspace files changed: full suite"
  "${nx[@]}" ${extra[@]+"${extra[@]}"}
  cargo test --profile fast-test --doc --workspace
elif [ ${#pkgs[@]} -gt 0 ]; then
  # every workspace package that depends (directly or not) on a changed one; only those are built and tested
  sel=$(cargo metadata --no-deps --format-version 1 | snake -c '
import json, sys
ws = json.load(sys.stdin)["packages"]
names = {p["name"] for p in ws}
users = {n: set() for n in names}
for p in ws:
    for d in p["dependencies"]:
        if d["name"] in names and d["name"] != p["name"]:
            users[d["name"]].add(p["name"])
todo, seen = list(sys.argv[1:]), set(sys.argv[1:])
while todo:
    for u in users.get(todo.pop(), ()):
        if u not in seen:
            seen.add(u); todo.append(u)
print(" ".join(sorted(seen)))' "${pkgs[@]}")
  echo "changed crates: ${pkgs[*]}"; echo "testing: $sel"
  pargs=(); for p in $sel; do pargs+=(-p "$p"); done
  cargo nextest run --profile fast-test --cargo-profile fast-test --no-fail-fast "${pargs[@]}" ${extra[@]+"${extra[@]}"}
  dargs=(); for p in "${pkgs[@]}"; do dargs+=(-p "$p"); done
  cargo test --profile fast-test --doc "${dargs[@]}"
else
  echo "no crate changed (docs / results / scripts only): nothing to test"
fi
bin=${CARGO_TARGET_DIR:-target}/fast-test/theta
if [ -x "$bin" ]; then scripts/check-docs.sh "$bin"; else echo "check-docs skipped: no $bin (build theta-cli with --profile fast-test)"; fi
# The architecture (refactor phase 6: strict, no violation allowed; plain bash, a second).
if ! arch=$(scripts/check-arch.sh --strict); then
  printf '%s\n' "$arch" | grep -e '^ *\[ \]' -e '^arch violations'
  exit 1
fi
printf '%s\n' "$arch" | tail -1
