#!/bin/bash
# Stream W33 "memory2": files written by the code before the node arena load in the new code with the
# same answers. The base build (origin/main 6a88692) solves a turn spot and saves it as theta's `.theta` and
# as Pio's `.cfr`; then the base build and the new build each open both files (`postflop_load`, and
# `postflop_node` on a line below the root) and the outputs are compared number by number
# (results/pre_perf_2026-12-15/compare.py, timing fields ignored).
#
#   results/memory2_2026-12-15/oldfiles.sh BASE_BIN NEW_BIN
#
# Spot: Kh7d2c5s, pot 100, stack 200, OOP "QQ-22,AK,AQ,KQ,JT,T9s", IP "AA-22,AK,AQ,KQ", bets 50 % + all-in, raises
# 100 %, 200 iterations or 0.5 % of the pot. No ante (the pot is dead money).
set -u
BASE=$1 NEW=$2
HERE=$(cd "$(dirname "$0")" && pwd)
TMP=${TMPDIR:-/tmp}/w33_old_$$
mkdir -p "$TMP"
export THETA_CACHE=off THETA_TUNE=off
spot='"board":"Kh7d2c5s","pot":100,"stack":200,"oop_range":"QQ-22,AK,AQ,KQ,JT,T9s","ip_range":"AA-22,AK,AQ,KQ","bets":{"turn":{"bet":"50,a","raise":"100"},"river":{"bet":"50,a","raise":"100"}},"accuracy":0.5,"max_iterations":200'
for ext in theta cfr; do
  "$BASE/theta" --json call postflop_solve "{$spot,\"save\":\"$TMP/old.$ext\"}" > "$TMP/solve_$ext.json" 2>&1 || { echo "solve .$ext failed"; head -c 300 "$TMP/solve_$ext.json"; }
  for l in base new; do
    b=$BASE; [ $l = new ] && b=$NEW
    "$b/theta" --json call postflop_load "{\"file\":\"$TMP/old.$ext\"}" > "$TMP/load_${ext}_$l.json" 2>&1
    "$b/theta" --json call postflop_node "{\"file\":\"$TMP/old.$ext\",\"line\":\"r:0:c:b50\",\"hands\":true}" > "$TMP/node_${ext}_$l.json" 2>&1
  done
  for what in load node; do
    grep -q '"error"' "$TMP/${what}_${ext}_base.json" && { echo "$what .$ext: error"; head -c 300 "$TMP/${what}_${ext}_base.json"; echo; }
    printf '%s .%s (saved by base): base vs new: ' "$what" "$ext"
    snake "$HERE/../pre_perf_2026-12-15/compare.py" "$TMP/${what}_${ext}_base.json" "$TMP/${what}_${ext}_new.json"
  done
done
ls -l "$TMP" | awk '{print $5, $9}'
rm -rf "$TMP"
