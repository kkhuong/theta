#!/usr/bin/env bash
# The runs of gpu_crossover_session.sh: gpu_crossover_jobs.sh OUTDIR EXAMPLES. ITERS, REPS, THREADS, SPOTS2, CLASSES shorten a trial.
set -uo pipefail
OUT=$1; BIN=$2
for th in ${THREADS:-8 16}; do
  export RAYON_NUM_THREADS=$th
  # A typical solve is a few hundred iterations; the small trees also at 50, where set-up weighs most.
  for c in ${CLASSES:-river_jam river_narrow river river_wide river_mid river_big turn_check turn_jam turn_river turn_narrow turn_mid turn}; do
    for n in ${ITERS:-50 300}; do
      case $c in turn) n=$((n / 3)) ;; esac
      RACE=$n REPS=${REPS:-5} timeout 150 "$BIN/gpu3_cubecl_bench" "$c" 2>&1 | sed -n 's/^RACE //p' >> "$OUT/race3.jsonl"
    done
  done
  for s in ${SPOTS2:-river_polar river river_big river_wide turn turn_big flop}; do
    SOLVES=${REPS:-3} timeout 200 "$BIN/gpu_profile" "$s" solve cpusolve >> "$OUT/solve2.jsonl" 2>&1
  done
done
