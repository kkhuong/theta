#!/bin/bash
# usage: inscount.sh mode spot iters [threads]  -> per-iteration instructions and cycles (all threads summed)
B=/Users/kkhuong/Code/theta/results/perf_2026-12-14/target/release/perfbench
T=${4:-11}
read i0 c0 < <(RAYON_NUM_THREADS=$T /usr/bin/time -l $B $1 $2 0 2>&1 | awk '/instructions retired/{i=$1} /cycles elapsed/{c=$1} END{print i, c}')
out=$(RAYON_NUM_THREADS=$T /usr/bin/time -l $B $1 $2 $3 2>&1)
read i1 c1 < <(echo "$out" | awk '/instructions retired/{i=$1} /cycles elapsed/{c=$1} END{print i, c}')
wall=$(echo "$out" | grep -E '^iters' | sed 's/.*median \([0-9.]*\)s.*/\1/')
echo "$1 $2 thr=$T: Ginstr/iter $(echo "scale=3; ($i1-$i0)/$3/1000000000" | bc)  Gcycles/iter $(echo "scale=3; ($c1-$c0)/$3/1000000000" | bc)  wall-median ${wall}s"
