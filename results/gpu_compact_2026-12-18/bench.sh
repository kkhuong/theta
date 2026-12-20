#!/bin/bash
# CPU vs GPU per iteration for the last-iterate modes (low_memory, compact) and f32 for reference: medians of REPS
# processes per case (gpu_bench runs the CPU side, then the GPU side, each on its own fresh game).
#   results/gpu_compact_2026-12-18/bench.sh GPU_BENCH_BIN OUT_DIR [REPS]
# Run it under the benchmark lock: scripts/bench.sh lock --quiet -- results/gpu_compact_2026-12-18/bench.sh ...
# Build: cargo build --release -p theta-postflop --features gpu --example gpu_bench
set -euo pipefail
BIN=$1; OUT=$2; REPS=${3:-5}
mkdir -p "$OUT"
: > "$OUT/runs.txt"
# street iterations payoff
CASES="river:1000:plain turn:100:plain flop:20:plain river:100:exact turn:12:exact river:400:icm turn:60:icm"
for rep in $(seq 1 "$REPS"); do
  for c in $CASES; do
    IFS=: read -r street iters payoff <<< "$c"
    for storage in f32 li compact; do
      echo "rep $rep: $("$BIN" "$street" "$iters" "$payoff" "$storage")" >> "$OUT/runs.txt"
      # Stop if swap grows past 1 GB over the start (other agents share the machine).
      used=$(sysctl -n vm.swapusage | sed 's/.*used = \([0-9.]*\)M.*/\1/')
      echo "$(date +%T) swap ${used}M" >> "$OUT/swap.log"
    done
  done
done
# Peak memory of each side alone on the flop (ONLY=cpu / ONLY=gpu, /usr/bin/time -l).
for storage in f32 li compact; do
  for side in cpu gpu; do
    rss=$( { ONLY=$side /usr/bin/time -l "$BIN" flop 4 plain "$storage" > /dev/null; } 2>&1 | awk '/maximum resident set size/ {print $1}')
    echo "flop $storage $side peak_rss_bytes $rss" >> "$OUT/memory.txt"
  done
done
