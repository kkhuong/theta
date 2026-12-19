#!/bin/bash
# The 3-way time / memory estimate against measured solves (refactor phase 6, item 2). For every spot of
# results/refactor_phase2_2026-12-16/3way/inputs: `estimate_only` (est_cpu_seconds_per_iteration, est_seconds,
# bytes) and REPS fresh solves under /usr/bin/time -l (CPU s, wall s, peak RSS / footprint, iterations, the
# solver's cpu_seconds and memory_mb). Run under the benchmark lock (scripts/bench.sh lock -- run.sh ...).
#
#   run.sh THETA_BINARY OUT_DIR [REPS] [spot ...]
#
# Settings: THETA_CACHE=off, THETA_TUNE=off, every core (the inputs set no thread count). No ante (the pot is dead
# money at the flop).
set -u
BIN=$1; OUT=$2; REPS=${3:-2}; shift 3 2>/dev/null || shift $#
IN=$(cd "$(dirname "$0")/../../refactor_phase2_2026-12-16/3way/inputs" && pwd)
SPOTS=${*:-"river_srp3 river_srp3_icm river_srp3_pko river_srp3_16bit river_limp4 turn_srp3 turn_srp3_icm flop_srp3_small"}
mkdir -p "$OUT"
export THETA_CACHE=off THETA_TUNE=off
[ -f "$OUT/runs.tsv" ] || printf 'spot\trep\twall_s\tcpu_s\trss_bytes\tfootprint_bytes\tload\n' > "$OUT/runs.tsv"
for s in $SPOTS; do
  snake -c "import json,sys; a=json.load(open('$IN/$s.json')); a['estimate_only']=True; print(json.dumps(a))" > "$OUT/$s.est_in.json"
  "$BIN" --json call postflop_solve_multiway "@$OUT/$s.est_in.json" > "$OUT/$s.est.json"
done
for rep in $(seq 1 "$REPS"); do
  for s in $SPOTS; do
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    /usr/bin/time -l "$BIN" --json call postflop_solve_multiway "@$IN/$s.json" > "$OUT/$s.$rep.json" 2> "$OUT/$s.$rep.time"
    wall=$(awk '/ real /{print $1}' "$OUT/$s.$rep.time")
    cpu=$(awk '/ real /{print $3 + $5}' "$OUT/$s.$rep.time")
    rss=$(awk '/maximum resident set size/{print $1}' "$OUT/$s.$rep.time")
    fp=$(awk '/peak memory footprint/{print $1}' "$OUT/$s.$rep.time")
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$s" "$rep" "$wall" "$cpu" "$rss" "$fp" "$load" | tee -a "$OUT/runs.tsv"
  done
done
