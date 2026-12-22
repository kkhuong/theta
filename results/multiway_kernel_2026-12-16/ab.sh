#!/bin/bash
# A/B of the 3-way spots: ROUNDS rounds of (old build, new build), one process per spot each, alternated, every
# run under the benchmark lock (run.sh takes it per pass). Writes OUT/old/times_<r>.tsv and OUT/new/times_<r>.tsv
# (and the answers of each pass, OUT/{old,new}/r<r>/<spot>.1.json).
#
#   ab.sh OLD_THETA NEW_THETA OUT [ROUNDS] [spot ...]
set -u
OLD=$1; NEW=$2; OUT=$3; ROUNDS=${4:-2}; shift 4 2>/dev/null || shift $#
HERE=$(cd "$(dirname "$0")" && pwd)
for r in $(seq 1 "$ROUNDS"); do
  for side in old new; do
    BIN=$OLD; [ "$side" = new ] && BIN=$NEW
    "$HERE/run.sh" "$BIN" "$OUT/$side/r$r" 1 "$@" > /dev/null
    cp "$OUT/$side/r$r/times.tsv" "$OUT/$side/times_$r.tsv"
  done
done
