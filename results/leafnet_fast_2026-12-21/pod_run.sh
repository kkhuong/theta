#!/bin/bash
# The measurement run of results/leafnet_fast_2026-12-21 on one Runpod CPU pod (cpu3c-32), from theta/ with $BIN the
# release examples and $OUT the results folder (results/leafnet_fgs_2026-12-20/pod/job.sh). Chip spots (no ante: a
# heads-up flop pot of 10bb, the stacks behind = SPR x pot).
#  1. focused tests of the new code (release);
#  2. in parallel, 16 threads each, until RUN_MIN:
#     A. leafnet_fast_bench: spots 5,000,000-5,000,219 (one LEAFNET_BLOCK), the 6 most frequent flops, every variant
#        (cold20 = today's solve; the others check every 2 iterations, so iterations-to-target are exact to 2)
#        and a tight truth (0.3 % of the pot or 300 iterations), cold and warm alternating per spot;
#     B. leafnet_data with LEAFNET_SUBS=2 from spot 7,000,000 (parents + their turn subgames);
#  3. the leaf net trained on B's parents alone and with the subgames (weights 1 and 0.3), held out: B's own held-out
#     families and every spot of results/leafnet_2026-12-14/data_v2.jsonl.
set -u
RUN_MIN=${RUN_MIN:-70}
cd /opt/theta
( cargo test --release -p theta-postflop --lib realize::tests 2>&1 | tail -15
  cargo test --release -p theta-preflop --lib leafnet::tests::split 2>&1 | tail -8 ) > $OUT/tests.txt 2>&1
end=$(( $(date +%s) + RUN_MIN * 60 ))
export THETA_THREADS=16 RAYON_NUM_THREADS=16
( LEAFNET_BENCH_FLOPS=6 LEAFNET_BENCH_VARIANTS=cold20,cold2,ws2_2,ws5_2,ws10_2,wr3_2,subs2 LEAFNET_TRUTH_TARGET=0.3 LEAFNET_TRUTH_MAXIT=300 \
  timeout $(( RUN_MIN * 60 )) $BIN/leafnet_fast_bench $OUT/bench.jsonl 5000000 220 > $OUT/bench.log 2>&1 ) &
( LEAFNET_SUBS=2 LEAFNET_OFFSET=7000000 LEAFNET_STOP_AT=$end LEAFNET_MIN_DISK_GB=2 \
  $BIN/leafnet_data $OUT/subs_data.jsonl 2000 > $OUT/subs_data.log 2>&1 ) &
wait
export THETA_THREADS=32 RAYON_NUM_THREADS=32
E=results/leafnet_2026-12-14/data_v2.jsonl
LEAFNET_EVAL_ONLY=$E $BIN/leafnet_train $OUT/subs_data.jsonl $OUT/net_parents.tdat 40 3 48 > $OUT/train_parents.log 2>&1
LEAFNET_EVAL_ONLY=$E $BIN/leafnet_train $OUT/subs_data.jsonl,$OUT/subs_data.sub.jsonl $OUT/net_subs.tdat 40 3 48 > $OUT/train_subs.log 2>&1
LEAFNET_EVAL_ONLY=$E LEAFNET_SUB_WEIGHT=0.3 $BIN/leafnet_train $OUT/subs_data.jsonl,$OUT/subs_data.sub.jsonl $OUT/net_subs03.tdat 40 3 48 > $OUT/train_subs03.log 2>&1
grep -h "ensemble\|subgame samples\|split:" $OUT/train_*.log
