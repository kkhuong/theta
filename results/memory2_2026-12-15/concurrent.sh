#!/bin/bash
# Stream W31 "layout" (copied by W33 "memory2", raw lines to raw/ here): several solves at once. JOBS processes of `pf_perf turn_srp` (theta-check's
# turn_srp: Kh7d2c5s, BB defend vs BTN open, pot 1000, stack 2000, bets 33/75 % + all-in, raises
# all-in only, cap 2, to 0.3 % of the pot; no ante) start together, RAYON_NUM_THREADS = 11 / JOBS
# each (rounded down, at least 1). One line per round in raw/LABEL_concurrent.txt: wall seconds of
# the round, summed CPU seconds, summed and largest peak RSS. Take the benchmark lock first.
#
#   results/layout_2026-12-15/concurrent.sh BIN_DIR LABEL [JOBS] [ROUNDS]
set -euo pipefail
BIN=$1 LABEL=$2 JOBS=${3:-4} ROUNDS=${4:-3}
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$HERE/raw/${LABEL}_concurrent.txt
TMP=${TMPDIR:-/tmp}/layout_conc_$$
mkdir -p "$TMP" "$HERE/raw"
export THETA_CACHE=off THETA_TUNE=off
THREADS=$(( 11 / JOBS )); [ "$THREADS" -ge 1 ] || THREADS=1
for r in $(seq 1 "$ROUNDS"); do
  start=$(date +%s.%N 2>/dev/null || date +%s)
  for j in $(seq 1 "$JOBS"); do
    RAYON_NUM_THREADS=$THREADS /usr/bin/time -l "$BIN/pf_perf" turn_srp > "$TMP/out$j.txt" 2> "$TMP/time$j.txt" &
  done
  wait
  wall=$(snake -c "import time,sys; print(round(time.time()-float(sys.argv[1]),3))" "$start")
  cpu=0 rss=0 maxrss=0
  for j in $(seq 1 "$JOBS"); do
    u=$(awk '/real/ {print $3 + $5}' "$TMP/time$j.txt")
    m=$(awk '/maximum resident set size/ {print $1}' "$TMP/time$j.txt")
    cpu=$(snake -c "print(round($cpu + $u, 2))")
    rss=$(( rss + m ))
    [ "$m" -gt "$maxrss" ] && maxrss=$m
  done
  echo "jobs=$JOBS threads=$THREADS wall=$wall cpu=$cpu rss_sum=$rss rss_max=$maxrss" | tee -a "$OUT"
done
rm -rf "$TMP"
