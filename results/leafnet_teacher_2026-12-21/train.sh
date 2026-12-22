#!/bin/bash
# Trains one tournament net per arm (arms.sn), the same settings for all, and scores each on every held-out truth spot
# (24 ICM spots, 8 flops, solved to the teacher's accuracy); score.sn adds paired bootstrap intervals.
#   BIN=<release examples folder> OUT=<folder> bash train.sh          (from theta/)
set -u
: "${BIN:?}" "${OUT:?}"
for a in normal200 teacher200 flops3 normal600 mixed600; do
  LEAFNET_TOUR=1 $BIN/leafnet_train $OUT/arm_$a.jsonl $OUT/net_$a.tdat ${EPOCHS:-60} ${NETS:-5} ${HIDDEN:-48} > $OUT/train_$a.log 2>&1 || { echo "training $a failed"; exit 1; }
  : > $OUT/score_$a.txt
  for n in $(sed -E 's/.*"n":([0-9]+).*/\1/' $OUT/truth.jsonl); do
    echo "spot $n" >> $OUT/score_$a.txt
    LEAFNET_OFFSET=$n LEAFNET_TOUR_NET=$OUT/net_$a.tdat $BIN/leafnet_icm_eval $OUT/truth.jsonl 1 8 >> $OUT/score_$a.txt 2>&1
  done
done
