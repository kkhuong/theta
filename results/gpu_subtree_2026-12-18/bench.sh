#!/bin/bash
# CPU vs the breadth-first GPU path (`gpu`, "levels") vs the subtree-major kernel (`gpu_subtree`, "subtree") per
# iteration: medians of REPS processes per case. Each repeat runs gpu_bench twice: CPU then levels in one process,
# subtree alone (ONLY=gpu) in another; which goes first alternates by repeat.
#   results/gpu_subtree_2026-12-18/bench.sh GPU_BENCH_BIN OUT_DIR [REPS] [CASES]
# CASES: space-separated spot:iterations:payoff:storage (default: the gate-1 river spots, chip EV, f32).
# Run it under the benchmark lock: scripts/bench.sh lock --quiet -- results/gpu_subtree_2026-12-18/bench.sh ...
# Build: cargo build --release -p theta-postflop --features gpu --example gpu_bench
# No ante: every spot starts postflop, the pot dead money at the root (1000 chips; river_polar 100).
set -euo pipefail
BIN=$1; OUT=$2; REPS=${3:-3}
CASES=${4:-"river_polar:4000:plain:f32 river:1000:plain:f32 river_big:300:plain:f32 river_wide:300:plain:f32"}
mkdir -p "$OUT"
: > "$OUT/runs.txt"
echo "start $(date) load $(sysctl -n vm.loadavg) swap $(sysctl -n vm.swapusage)" > "$OUT/meta.txt"
for rep in $(seq 1 "$REPS"); do
  for c in $CASES; do
    IFS=: read -r spot iters payoff storage <<< "$c"
    a() { echo "rep $rep: $("$BIN" "$spot" "$iters" "$payoff" "$storage" 2>/dev/null)" >> "$OUT/runs.txt"; }
    b() { echo "rep $rep: $(GPU_SUBTREE=1 ONLY=gpu "$BIN" "$spot" "$iters" "$payoff" "$storage" 2>&1 | tr '\n' ' ')" >> "$OUT/runs.txt"; }
    if [ $((rep % 2)) -eq 1 ]; then a; b; else b; a; fi
    echo "$(date +%T) $c swap $(sysctl -n vm.swapusage | sed 's/.*used = \([0-9.]*M\).*/\1/') load $(sysctl -n vm.loadavg)" >> "$OUT/swap.log"
  done
done
echo "end $(date) load $(sysctl -n vm.loadavg) swap $(sysctl -n vm.swapusage)" >> "$OUT/meta.txt"
snake "$(dirname "$0")/summary.py" "$OUT/runs.txt" > "$OUT/summary.md"
cat "$OUT/summary.md"
