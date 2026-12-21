#!/bin/bash
# The storage comparison: every spot x storage, REPS times, the storages in a rotating order per spot, one process each
# (run_one.sh). Run under the benchmark lock:
#   scripts/bench.sh lock --quiet -- results/storage_compare_2026-12-20/matrix.sh THETA_BIN OUT_DIR REPS
#   SPOTS="flop_small ..." STORAGES="f32 ..." override the lists.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=$1; OUT=$2; REPS=$3
SPOTS=${SPOTS:-"turn turn_wet flop_small flop_mono"}
read -r -a ST <<< "${STORAGES:-f32 f32_dcfrp low_memory 16bit compact}"
mkdir -p "$OUT"
for rep in $(seq "$REPS"); do
  for spot in $SPOTS; do
    n=${#ST[@]}
    for k in $(seq 0 $((n - 1))); do
      st=${ST[$(( (k + rep) % n ))]}
      echo "$(date +%H:%M:%S) rep $rep $spot $st load $(sysctl -n vm.loadavg)" >> "$OUT/progress.log"
      REP=$rep OUTDIR="$OUT/answers" "$HERE/run_one.sh" "$BIN" "${LABEL:-main}" "$spot" "$st" "${EXTRA:-}" | tee -a "$OUT/runs.tsv"
    done
  done
done
