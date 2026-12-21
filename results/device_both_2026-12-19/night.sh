#!/usr/bin/env bash
# The night measurements of results/device_both_2026-12-19, in order, each under the benchmark lock on a quiet machine:
#   1. report.sh: the 6-flop report, CPU worker alone vs with a GPU worker (3 repeats each, alternating);
#   2. the GPU worker's threads: THETA_BATCH_GPU_THREADS 1 and 4 (both only, 1 run each; 2 is report.sh's);
#   3. theta tune (default profile) into a tuning file of its own (never the user's), its table saved here.
#   results/device_both_2026-12-19/night.sh THETA_BIN
set -euo pipefail
BIN=${1:?theta binary}
HERE=$(cd "$(dirname "$0")" && pwd)
LOCK=/Users/kkhuong/Code/theta/scripts/bench.sh
"$LOCK" lock --quiet -- "$HERE/report.sh" "$BIN" "$HERE/raw/report" 3
for t in 1 4; do
  "$LOCK" lock --quiet -- env THETA_BATCH_GPU_THREADS=$t bash -c '
    out='"$HERE"'/raw/gpu_threads_'$t'; mkdir -p "$out"
    "'"$HERE"'/report.sh" "'"$BIN"'" "$out" 1 >/dev/null 2>&1 || true'
done
mkdir -p "$HERE/raw/tune"
"$LOCK" lock --quiet -- env THETA_TUNING_FILE="$HERE/raw/tune/tuning.json" THETA_CACHE=off \
  "$BIN" tune > "$HERE/raw/tune/tune.txt" 2>&1 || true
# 4. the full mode (theta tune --thorough: the flop classes too), the table of results/tune_any_machine_2026-12-19.
mkdir -p "$HERE/raw/tune_thorough"
"$LOCK" lock --quiet -- env THETA_TUNING_FILE="$HERE/raw/tune_thorough/tuning.json" THETA_CACHE=off \
  "$BIN" tune --thorough > "$HERE/raw/tune_thorough/tune.txt" 2>&1 || true
