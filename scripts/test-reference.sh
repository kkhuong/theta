#!/usr/bin/env bash
# The Sims Library on the user's own reference packs (crates/theta-api/tests/reference_packs.rs): opt-in and local
# only. GTO Wizard, Octopi and Range Library packs may be used for testing on this Mac or on a private cloud machine,
# never committed, never in goldens, results, screenshots or public CI. The test prints counts and pass/fail only.
#
#   scripts/test-reference.sh [DIR:DIR:...]
#
# Folders: the argument, else THETA_REFERENCE_DIRS, else the usual local ones (poker-coach's reports/charts: gtow,
# octopi, library). Runs at low priority with at most 6 threads; set CARGO_TARGET_DIR to share a build.
set -euo pipefail
cd "$(dirname "$0")/.."
charts="${POKER_COACH_CHARTS:-$HOME/Code/poker-coach/reports/charts}"
dirs="${1:-${THETA_REFERENCE_DIRS:-$charts/gtow:$charts/octopi:$charts/library}}"
found=""
IFS=: read -ra list <<< "$dirs"
for d in "${list[@]}"; do [ -d "$d" ] && found="${found:+$found:}$d"; done
if [ -z "$found" ]; then
  echo "test-reference: no reference folder found ($dirs); nothing to test"
  exit 0
fi
export THETA_REFERENCE_DIRS="$found" THETA_THREADS="${THETA_THREADS:-6}" CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-6}" THETA_CACHE=off
exec nice -n 20 cargo test --profile fast-test -p theta-api --test reference_packs -- --nocapture --test-threads 1
