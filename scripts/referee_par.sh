#!/bin/bash
# Run the referee over a flop set with several flops at once, splitting the cores and the RAM between jobs.
#   scripts/referee_par.sh <ranges.json> <flops.json> <octopi|gtow> <out.jsonl> [jobs] [first] [last]
# Default jobs: 2 on this M3 Pro (11 cores, 18 GB): each job gets cores/jobs rayon threads and (RAM*0.6)/jobs GB, and
# the referee compresses a flop to 16 bits when it would not fit (no swap). Jobs take the next flop from a shared queue
# (mkdir lock), so heavy boards don't leave a job idle (a fixed split did: 2026-12-13). Output appended to <out>, one
# line per flop in finishing order; logs <out>.jobN.log.
set -e
R=$1; F=$2; S=$3; OUT=$4; J=${5:-2}
CORES=$(sysctl -n hw.logicalcpu); MEM=$(sysctl -n hw.memsize)
N=$(node -e "console.log(require(require('path').resolve('$F')).length)")
FIRST=${6:-0}; LAST=${7:-$((N - 1))}
export RAYON_NUM_THREADS=$(( (CORES + J - 1) / J ))
export THETA_MEM_GB=$(node -e "console.log(($MEM*0.6/1e9/$J).toFixed(1))")
BIN=$(cd "$(dirname "$0")/.." && pwd)/target/release/referee
Q=$(mktemp -d); echo $FIRST > $Q/next
echo "flops $FIRST-$LAST, $J jobs x $RAYON_NUM_THREADS threads, ${THETA_MEM_GB} GB each"
take() { while ! mkdir $Q/lock 2>/dev/null; do sleep 0.1; done; local i=$(cat $Q/next); echo $((i + 1)) > $Q/next; rmdir $Q/lock; echo $i; }
for ((j=0; j<J; j++)); do
  ( while true; do i=$(take); [ $i -gt $LAST ] && break
      "$BIN" "$R" "$F" "$S" "$OUT.job$j.jsonl" $i $i 2>> "$OUT.job$j.log"; done ) &
done
wait
cat "$OUT".job*.jsonl >> "$OUT" && rm "$OUT".job*.jsonl; rm -rf $Q
echo done
