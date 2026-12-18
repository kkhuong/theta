#!/bin/bash
# The timings of results/arena_storage_2026-12-18, in the night window (22:00-08:00) under the benchmark lock:
#   1. scripts/bench.sh ab on theta's postflop benchmark cases (k72r, turn, river, river2k, report, save, conc_turn4,
#      treebuild), 3 repeats, base and new alternating (their own settings: no ante, theta-check's ranges);
#   2. ab_spots.sh on the GTO Wizard spots (ante 0.125bb each from the stack), 3 repeats, under `bench.sh lock --quiet`.
#   night.sh BASE_DIR NEW_DIR OUT_DIR      (each DIR: theta, pf_perf, pf_mem, fgs_bench)
set -u
# One memory limit for both builds (the default is half of what is available, and the new build counts that honestly
# on macOS: postflop_report's flops would otherwise pick another storage on one side only).
export THETA_MEMORY_MB=12000
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
BASE=$1; NEW=$2; OUT=$3
mkdir -p "$OUT"
"$THETA/scripts/bench.sh" ab "$BASE" "$NEW" "$OUT/bench" --reps 3 --only k72r,turn,river,river2k,report,save,conc_turn4,treebuild \
  > "$OUT/bench_ab.log" 2>&1
echo "bench ab exit $?" >> "$OUT/bench_ab.log"
"$THETA/scripts/bench.sh" lock --quiet -- "$HERE/ab_spots.sh" "$BASE/theta" "$NEW/theta" "$OUT/spots" 3 > "$OUT/spots.log" 2>&1
echo "spots exit $?" >> "$OUT/spots.log"
snake "$HERE/summary.sn" "$OUT/spots" > "$OUT/spots/summary.md"
