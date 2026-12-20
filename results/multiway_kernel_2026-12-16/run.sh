#!/bin/bash
# The 3-way comparison (results/refactor_phase2_2026-12-16/3way/run.sh, its inputs): every spot of inputs/ through `theta --json call
# postflop_solve_multiway`, REPS fresh processes each, under /usr/bin/time -l and the shared
# benchmark lock. Writes OUT/<spot>.<rep>.json (the answer), OUT/<spot>.<rep>.time and
# OUT/times.tsv (spot, rep, wall s, user+sys s, peak RSS bytes, peak footprint bytes).
#
#   run.sh THETA_BINARY OUT_DIR [REPS] [spot ...]
#
# Settings: THETA_CACHE=off, THETA_TUNE=off, every core (the inputs set no thread count).
# No ante (the pot is dead money at the flop; see results/multiway_2026-12-14.md).
set -u
BIN=$1; OUT=$2; REPS=${3:-3}; shift 3 2>/dev/null || shift $#
HERE=$(cd "$(dirname "$0")/../refactor_phase2_2026-12-16/3way" && pwd)
SPOTS=${*:-"river_srp3 river_srp3_icm river_srp3_pko river_srp3_16bit river_srp3_pcfr river_srp3_mccfr river_limp4 turn_srp3 turn_srp3_icm flop_srp3_small"}
LOCK=${BENCH_LOCK:-/Users/kkhuong/Code/.bench_lock}
mkdir -p "$OUT"
OWNER="3way $$ $(date +%s)"
until mkdir "$LOCK" 2>/dev/null; do sleep 15; done
echo "$OWNER" > "$LOCK/owner"
trap '[ "$(cat "$LOCK/owner" 2>/dev/null)" = "$OWNER" ] && rm -rf "$LOCK"' EXIT
export THETA_CACHE=off THETA_TUNE=off
for rep in $(seq 1 "$REPS"); do
  for s in $SPOTS; do
    /usr/bin/time -l "$BIN" --json call postflop_solve_multiway "@$HERE/inputs/$s.json" > "$OUT/$s.$rep.json" 2> "$OUT/$s.$rep.time"
    wall=$(awk '/ real /{print $1}' "$OUT/$s.$rep.time")
    cpu=$(awk '/ real /{print $3 + $5}' "$OUT/$s.$rep.time")
    rss=$(awk '/maximum resident set size/{print $1}' "$OUT/$s.$rep.time")
    fp=$(awk '/peak memory footprint/{print $1}' "$OUT/$s.$rep.time")
    printf "%s\t%s\t%s\t%s\t%s\t%s\n" "$s" "$rep" "$wall" "$cpu" "$rss" "$fp" | tee -a "$OUT/times.tsv"
  done
done
