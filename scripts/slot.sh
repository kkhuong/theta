#!/usr/bin/env bash
# Permanent worktree slots for theta work, each with its own warm build folder at a fixed path.
#
#   scripts/slot.sh start SLOT BRANCH [BASE]   reset (or create) slot SLOT on a new branch BRANCH from BASE (main)
#   scripts/slot.sh path SLOT                  the slot's checkout (the monorepo root; theta is SLOT_PATH/theta)
#   scripts/slot.sh target SLOT                the slot's CARGO_TARGET_DIR
#   scripts/slot.sh env SLOT                   `export CARGO_TARGET_DIR=...` for eval
#   scripts/slot.sh verify SLOT                fail if a built test binary carries another checkout's path
#   scripts/slot.sh clean SLOT                 clean theta's own crates from the slot's build folder (registry crates stay)
#   scripts/slot.sh list                       slots, branches, build folder sizes
#   scripts/slot.sh run SLOT [--] CMD...        run CMD (a build or test) in SLOT's theta/ with its CARGO_TARGET_DIR,
#                                              after waiting while a timing run holds the benchmark lock
#                                              (scripts/bench.sh wait; in the night window 22:00-08:00 any holder)
#
# Slots: `main` is the main checkout (~/Code, build folder ~/Code/.theta-target); any other name (a, b, ...) is the
# worktree ~/code-wt-theta-NAME with the build folder ~/Code/.theta-target-NAME. A slot keeps its path from phase to
# phase, so its build folder stays warm and valid. Never point one build folder at two checkouts: cargo does not
# rebuild workspace crates when the checkout path changes, and `env!("CARGO_MANIFEST_DIR")` (theta-update, the
# golden tests, theta-core's data folder) keeps the other checkout's path (2026-12-16). A new slot's build folder
# is seeded as a copy-on-write clone of main's with theta's own crates cleaned, so only theta's crates rebuild.
set -euo pipefail

CODE=/Users/kkhuong/Code
die() { echo "slot.sh: $*" >&2; exit 1; }

slot_path() { if [ "$1" = main ]; then echo "$CODE"; else echo "/Users/kkhuong/code-wt-theta-$1"; fi; }
slot_target() { if [ "$1" = main ]; then echo "$CODE/.theta-target"; else echo "$CODE/.theta-target-$1"; fi; }

# theta's workspace crates, from Cargo.toml's members.
members() {
  sed -n '/^members = \[/,/^\]/p' "$1/theta/Cargo.toml" | grep -o 'crates/[a-z0-9-]*' | while read -r dir; do
    sed -n 's/^name = "\(.*\)"/\1/p' "$1/theta/$dir/Cargo.toml" | head -1
  done
}

clean_workspace_crates() { # checkout target
  local args=() p prof
  for p in $(members "$1"); do args+=(-p "$p"); done
  for prof in fast-test release; do
    [ -d "$2/$prof" ] || continue
    (cd "$1/theta" && CARGO_TARGET_DIR="$2" cargo clean --profile "$prof" "${args[@]}" 2>&1 | tail -1)
  done
}

verify() { # slot: the current test binaries (fast-test, as nextest builds them) must only name this slot's checkout
  local path target bad=0 other mine
  path=$(slot_path "$1"); target=$(slot_target "$1")
  [ -d "$target/fast-test" ] || { echo "no fast-test build yet in $target"; return 0; }
  # A path string can sit right after other text in the binary, so only the end of each match is compared.
  mine=$(printf '%s' "$path/theta/crates/" | sed 's/[.]/\\./g')
  local list; list=$(mktemp)
  (cd "$path/theta" && CARGO_TARGET_DIR="$target" cargo nextest list --cargo-profile fast-test --workspace \
     --list-type binaries-only --message-format json 2>/dev/null) | snake -c '
import json, sys
for b in json.load(sys.stdin)["rust-binaries"].values():
    print(b["binary-path"])' > "$list"
  other=$(MINE="$mine" xargs -P 8 -n 1 sh -c 'LC_ALL=C grep -aoE "/[A-Za-z0-9._/-]*/theta/crates/" "$1" | sort -u \
            | grep -v "${MINE}\$" | sed "s|^|$1: |" | head -1' _ < "$list")
  rm -f "$list"
  if [ -n "$other" ]; then echo "$other" | sed 's/^/stale path in /'; bad=1; fi
  [ $bad = 0 ] && echo "verify $1: the test binaries name only $path" || {
    echo "fix: scripts/slot.sh clean $1 (theta's crates only; registry crates stay warm)" >&2; return 1; }
}

case "${1:-}" in
  path) [ $# = 2 ] || die "usage: path SLOT"; slot_path "$2" ;;
  target) [ $# = 2 ] || die "usage: target SLOT"; slot_target "$2" ;;
  env) [ $# = 2 ] || die "usage: env SLOT"; echo "export CARGO_TARGET_DIR=$(slot_target "$2")" ;;
  verify) [ $# = 2 ] || die "usage: verify SLOT"; verify "$2" ;;
  clean) [ $# = 2 ] || die "usage: clean SLOT"; clean_workspace_crates "$(slot_path "$2")" "$(slot_target "$2")" ;;
  run)
    [ $# -ge 3 ] || die "usage: run SLOT [--] CMD..."
    slot=$2; shift 2; [ "$1" = -- ] && shift
    path=$(slot_path "$slot"); [ -d "$path/theta" ] || die "no slot $slot ($path)"
    "$(cd "$(dirname "$0")" && pwd)/bench.sh" wait
    cd "$path/theta"; export CARGO_TARGET_DIR=$(slot_target "$slot"); exec "$@" ;;
  list)
    git -C "$CODE" worktree list | grep -E "^$CODE |code-wt-theta-" || true
    du -sh "$CODE"/.theta-target "$CODE"/.theta-target-* 2>/dev/null || true ;;
  start)
    [ $# -ge 3 ] || die "usage: start SLOT BRANCH [BASE]"
    slot=$2; branch=$3; base=${4:-main}
    [ "$slot" != main ] || die "the main checkout is not reset by this script"
    path=$(slot_path "$slot"); target=$(slot_target "$slot")
    if [ -d "$path" ]; then
      [ -z "$(git -C "$path" status --porcelain --untracked-files=no)" ] || die "$path has uncommitted changes"
      old=$(git -C "$path" branch --show-current)
      if [ -n "$old" ] && [ -n "$(git -C "$CODE" log --oneline "$base..$old" 2>/dev/null)" ]; then
        die "$old has commits not in $base; merge it (scripts/integrate.sh --queue $old) or delete the branch first"
      fi
      git -C "$path" checkout -q -B "$branch" "$base"
      [ -z "$old" ] || [ "$old" = "$branch" ] || git -C "$CODE" branch -D "$old" >/dev/null 2>&1 || true
    else
      git -C "$CODE" worktree add -q -b "$branch" "$path" "$base"
    fi
    if [ ! -d "$target" ] && [ -d "$CODE/.theta-target" ]; then
      echo "seeding $target from main's build folder (copy-on-write clone)"
      cp -c -R "$CODE/.theta-target" "$target"
      clean_workspace_crates "$path" "$target"
    fi
    echo "slot $slot: $path/theta on $branch (from $base)"
    echo "export CARGO_TARGET_DIR=$target" ;;
  *) sed -n '2,/^set /p' "$0" | grep '^#'; exit 1 ;;
esac
