#!/bin/bash
# Net error with and without the turn-subgame samples: 5 seeds per arm, the same held-out set (every spot of
# leafnet_2026-12-14/data_v2.jsonl plus the held-out families of the new data). parents_long: the parents alone for as
# many gradient steps as the arms with subgames get (5.5x the rows).   train.sh OUT BIN   (from theta/)
OUT=$1 BIN=$2; T=$OUT/train; mkdir -p $T
export THETA_THREADS=8 RAYON_NUM_THREADS=8 LEAFNET_EVAL_ONLY=results/leafnet_2026-12-14/data_v2.jsonl
P=$OUT/subs_data.jsonl S=$OUT/subs_data.sub.jsonl
$BIN/leafnet_train $P $T/parents.tdat 40 5 48 > $T/parents.log 2>&1 &
$BIN/leafnet_train $P $T/parents_long.tdat 220 5 48 > $T/parents_long.log 2>&1 &
$BIN/leafnet_train $P,$S $T/subs.tdat 40 5 48 > $T/subs.log 2>&1 &
LEAFNET_SUB_WEIGHT=0.3 $BIN/leafnet_train $P,$S $T/subs03.tdat 40 5 48 > $T/subs03.log 2>&1 &
wait; touch $T/done
