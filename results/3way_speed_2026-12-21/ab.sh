#!/bin/bash
# A/B of the 3-way spots (results/3way_speed_2026-12-21): ROUNDS rounds; in each, every spot runs once on each build,
# which build goes first alternating by round, so background load hits both alike. Every run is a fresh
# `theta --json call postflop_solve_multiway @inputs/SPOT.json` under /usr/bin/time -l. Run it inside one session of
# the benchmark lock:  scripts/bench.sh lock --quiet -- results/3way_speed_2026-12-21/ab.sh BASE NEW OUT 3
# Writes OUT/times.tsv (round, side, spot, wall s, user+sys s, peak RSS bytes, sha256 of the answer without its
# timing fields) and OUT/<side>/<spot>.<round>.json.
#
#   ab.sh BASE_THETA NEW_THETA OUT [ROUNDS] [spot ...]
#
# THETA_CACHE=off, THETA_TUNE=off. No ante: the pot is dead money at the flop (inputs/*.json).
set -u
BASE=$1; NEW=$2; OUT=$3; ROUNDS=${4:-3}; shift 4 2>/dev/null || shift $#
HERE=$(cd "$(dirname "$0")" && pwd)
SPOTS=${*:-"leaf3 leaf3_turnbet flop_srp3_small turn_srp3 turn_srp3_icm river_srp3"}
export THETA_CACHE=off THETA_TUNE=off
mkdir -p "$OUT/base" "$OUT/new"
strip() { snake -c 'import json,sys,hashlib
d=json.load(open(sys.argv[1]))
def s(x):
    if isinstance(x,dict): return {k:s(v) for k,v in x.items() if k not in ("seconds","cpu_seconds","build_seconds","threads")}
    if isinstance(x,list): return [s(v) for v in x]
    return x
print(hashlib.sha256(json.dumps(s(d),sort_keys=True).encode()).hexdigest()[:16])' "$1"; }
for r in $(seq 1 "$ROUNDS"); do
  if [ $((r % 2)) = 1 ]; then ORDER="base new"; else ORDER="new base"; fi
  for s in $SPOTS; do
    for side in $ORDER; do
      BIN=$BASE; [ "$side" = new ] && BIN=$NEW
      o="$OUT/$side/$s.$r"
      /usr/bin/time -l "$BIN" --json call postflop_solve_multiway "@$HERE/inputs/$s.json" > "$o.json" 2> "$o.time"
      wall=$(awk '/ real /{print $1}' "$o.time")
      cpu=$(awk '/ real /{print $3 + $5}' "$o.time")
      rss=$(awk '/maximum resident set size/{print $1}' "$o.time")
      printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$r" "$side" "$s" "$wall" "$cpu" "$rss" "$(strip "$o.json")" | tee -a "$OUT/times.tsv"
    done
  done
done
