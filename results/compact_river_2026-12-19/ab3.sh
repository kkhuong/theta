#!/bin/bash
# Base (main), lever 1 (river rows without blocked hands; a build with river sharing off) and lever 2 (shared river
# subtrees) on the GTO Wizard spots in compact storage: every case REPS times, the builds in a rotating order, one
# process each through mem.sh (peak RSS, wall, the solve's own time, the answer).
# Run under the benchmark lock: scripts/bench.sh lock --quiet -- results/compact_river_2026-12-19/ab3.sh ...
#   ab3.sh OUT_DIR REPS LABEL=THETA_BIN LABEL=THETA_BIN LABEL=THETA_BIN
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$1; REPS=$2; shift 2; BUILDS=("$@")
mkdir -p "$OUT"
CASES="river:compact:300 turn:compact:100 flop_small:compact:20 flop_light:compact:6"
for rep in $(seq "$REPS"); do
  for c in $CASES; do
    IFS=: read -r spot st it <<< "$c"
    n=${#BUILDS[@]}
    for k in $(seq 0 $((n - 1))); do
      lb=${BUILDS[$(( (k + rep) % n ))]}
      label=${lb%%=*}; bin=${lb#*=}
      OUTDIR="$OUT/answers" "$HERE/mem.sh" "$bin" "$label" "$spot" "$st" "$it" | sed "s/^/$rep\t/" | tee -a "$OUT/runs.tsv"
    done
  done
done
