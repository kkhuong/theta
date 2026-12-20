#!/bin/bash
# Old vs new on the GTO Wizard spots (spots.json): every case REPS times, the two builds alternating (which goes
# first alternates by repeat), one process each through mem.sh (peak RSS, wall, the solve's own time, the answer).
# Run under the benchmark lock in a quiet machine: scripts/bench.sh lock --quiet -- results/arena_storage_2026-12-18/ab_spots.sh ...
#   ab_spots.sh BASE_THETA NEW_THETA OUT_DIR [REPS]
# Cases: spot, storage, iterations (accuracy 0.01 %, so every iteration runs), 11 threads, CPU.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
BASE=$1; NEW=$2; OUT=$3; REPS=${4:-3}
mkdir -p "$OUT"
CASES="river:f32:300 river:compact:300 turn:f32:100 turn:16bit:100 turn:low_memory:100 turn:compact:100 \
flop_small:f32:20 flop_small:16bit:20 flop_small:low_memory:20 flop_small:compact:20 flop_light:compact:6"
for rep in $(seq "$REPS"); do
  for c in $CASES; do
    IFS=: read -r spot st it <<< "$c"
    if [ $((rep % 2)) = 1 ]; then order="base new"; else order="new base"; fi
    for side in $order; do
      bin=$BASE; [ "$side" = new ] && bin=$NEW
      OUTDIR="$OUT/answers" "$HERE/mem.sh" "$bin" "$side" "$spot" "$st" "$it" | sed "s/^/$rep\t/" | tee -a "$OUT/runs.tsv"
    done
  done
done
