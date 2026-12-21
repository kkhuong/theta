#!/bin/bash
# Run every referee2 solve (2 range sets x 3 trees x 12 flops) with postflop-solver, under a 5 GB RAM budget shared
# with other work (trees in the order of $TREES, default "c b a"): a job over 2.3 GB (compressed, from memory_dry.txt) runs alone on all cores, smaller ones run two
# at a time (6 threads each). Before each start, waits while swap use is above 3.5 GB. Skips solves already in runs/.
#   scripts/run_all.sh            (from results/referee2_2026-12-14)
cd "$(dirname "$0")/.."
BIN=../../target-referee2/release/referee2
F=../referee_bb_vs_co_20bb/flops44.json
FLOPS="0 1 3 6 8 9 11 13 17 22 31 34"
idx() { case $1 in AcTc6d) echo 0;; Kc9d5c) echo 1;; AcTd6h) echo 3;; 8c5c4d) echo 6;; Qc8d6h) echo 8;; Tc7c2d) echo 9;;
  9c5d5h) echo 11;; 8c5d4h) echo 13;; AcKdKh) echo 17;; AcTc6c) echo 22;; Tc8c7d) echo 31;; Qc8c6c) echo 34;; esac; }
swapwait() { while true; do u=$(sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9.]+)M.*/\1/'); [ "${u%.*}" -lt 3500 ] && break; echo "swap ${u}M, waiting"; sleep 30; done; }
done_already() { [ -f runs/$1_$2.jsonl ] && grep -q "\"i\":$3," runs/$1_$2.jsonl; }
run() { # scenario tree index threads
  RAYON_NUM_THREADS=$4 $BIN ranges2.json $F $1 $2 runs/$1_$2.jsonl $3 2>> runs/log.txt; }
# trees in the order given (default c b a: the richer trees first; tree a also exists from the first referee at 0.5%),
# within a tree the jobs sorted by memory, largest first: "mem scenario tree index"
for T in ${TREES:-c b a}; do
JOBS=$(awk -v t=$T 'substr($4,1,1)==t {print $8, $1, t, $2}' memory_dry.txt | sort -rn)
big=(); small=()
while read m s t b; do i=$(idx $b); done_already $s $t $i && continue
  if awk "BEGIN{exit !($m > 2.3)}"; then big+=("$s $t $i"); else small+=("$s $t $i"); fi; done <<< "$JOBS"
echo "tree $T: big ${#big[@]} small ${#small[@]}"
for j in "${big[@]}"; do swapwait; echo "$(date +%T) $j"; run $j 11; done
for ((k=0; k<${#small[@]}; k+=2)); do swapwait; echo "$(date +%T) ${small[k]} | ${small[k+1]}"
  run ${small[k]} 6 & [ -n "${small[k+1]}" ] && run ${small[k+1]} 6 & wait; done
done
echo "$(date +%T) all done"
