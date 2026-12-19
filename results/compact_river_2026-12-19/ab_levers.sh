#!/bin/bash
# Each compact lever alone and both (results/compact_river_2026-12-19, "Levers on demand"): the four spots in compact
# storage, REPS times, the configurations in a rotating order, one process each through mem.sh (peak RSS, wall, the
# solve's own time, the answer; the no-swap watchdog). A configuration is LABEL=THETA_BIN or LABEL=THETA_BIN@LEVERS
# (THETA_COMPACT_LEVERS for that process: off, trim, share, on; "auto" or nothing leaves the solve's own choice).
# Run under the benchmark lock: scripts/bench.sh lock --quiet -- results/compact_river_2026-12-19/ab_levers.sh ...
#   ab_levers.sh OUT_DIR REPS CONFIG [CONFIG ...]   (CASES="spot:storage:iterations ..." overrides the cases)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$1; REPS=$2; shift 2; CONFIGS=("$@")
mkdir -p "$OUT"
EXTRA=${EXTRA:-'{}'}
CASES=${CASES:-"river:compact:300 turn:compact:100 flop_small:compact:20 flop_light:compact:6"}
for rep in $(seq "$REPS"); do
  for c in $CASES; do
    IFS=: read -r spot st it <<< "$c"
    n=${#CONFIGS[@]}
    for k in $(seq 0 $((n - 1))); do
      cf=${CONFIGS[$(( (k + rep) % n ))]}
      label=${cf%%=*}; rest=${cf#*=}; bin=${rest%@*}; lev=""
      [ "$rest" != "$bin" ] && lev=${rest##*@}
      if [ -n "$lev" ] && [ "$lev" != auto ]; then
        THETA_COMPACT_LEVERS=$lev OUTDIR="$OUT/answers" "$HERE/mem.sh" "$bin" "$label" "$spot" "$st" "$it" "$EXTRA"
      else
        env -u THETA_COMPACT_LEVERS OUTDIR="$OUT/answers" "$HERE/mem.sh" "$bin" "$label" "$spot" "$st" "$it" "$EXTRA"
      fi | sed "s/^/$rep\t/" | tee -a "$OUT/runs.tsv"
    done
  done
done
