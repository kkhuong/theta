#!/bin/bash
# CPU vs the GPU (subtree kernel) vs both (CPU+GPU split, gpu_split) per iteration: medians of REPS processes per
# case and mode, each mode in its own process (ONLY=cpu / ONLY=gpu), the order rotating by repeat.
#   scripts/bench.sh lock --quiet -- results/gpu_both_2026-12-19/bench.sh GPU_BENCH_BIN OUT_DIR [REPS] [CASES] [MODES]
# CASES: spot:iterations:payoff:storage (default turn and flop, chip EV, f32 and low_memory).
# MODES: cpu gpu both (calibrated share) and split-SHARE for a fixed share (default: cpu gpu both).
# Build: cargo build --release -p theta-postflop --features gpu --example gpu_bench
# No ante: the spots start postflop, the pot dead money at the root (1000 chips).
set -euo pipefail
BIN=$1; OUT=$2; REPS=${3:-3}
CASES=${4:-"turn:30:plain:f32 turn:30:plain:li flop:8:plain:f32 flop:8:plain:li"}
MODES=${5:-"cpu gpu both"}
mkdir -p "$OUT"
: > "$OUT/runs.txt"
echo "start $(date) load $(sysctl -n vm.loadavg) swap $(sysctl -n vm.swapusage)" > "$OUT/meta.txt"
run() { # mode spot iters payoff storage
  local m=$1; shift
  case $m in
    cpu) ONLY=cpu "$BIN" "$@" 2>&1 ;;
    gpu) GPU_SUBTREE=1 ONLY=gpu "$BIN" "$@" 2>&1 ;;
    both) GPU_SPLIT=auto ONLY=gpu "$BIN" "$@" 2>&1 ;;
    split-*) GPU_SPLIT=${m#split-} ONLY=gpu "$BIN" "$@" 2>&1 ;;
  esac | tr '\n' ' '
}
for rep in $(seq 1 "$REPS"); do
  for c in $CASES; do
    IFS=: read -r spot iters payoff storage <<< "$c"
    set -- $MODES
    n=$#; k=$(( (rep - 1) % n ))
    modes=("$@"); ordered=("${modes[@]:k}" "${modes[@]:0:k}")
    for m in "${ordered[@]}"; do
      echo "rep $rep mode $m case $c: $(run "$m" "$spot" "$iters" "$payoff" "$storage")" >> "$OUT/runs.txt"
    done
    echo "$(date +%T) $c swap $(sysctl -n vm.swapusage | sed 's/.*used = \([0-9.]*M\).*/\1/') load $(sysctl -n vm.loadavg)" >> "$OUT/swap.log"
  done
done
echo "end $(date) load $(sysctl -n vm.loadavg) swap $(sysctl -n vm.swapusage)" >> "$OUT/meta.txt"
snake "$(dirname "$0")/summary.py" "$OUT/runs.txt" > "$OUT/summary.md"
cat "$OUT/summary.md"
