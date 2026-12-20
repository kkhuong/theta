#!/bin/bash
# Training data for the tournament net on a Runpod CPU pod (README "Step 2"): MINUTES of leafnet_data, half the
# workers under FGS payoffs (LEAFNET_FGS=1, depth 2: spot numbers from 3,100,000) and half under ICM payoffs
# (LEAFNET_ICM=1: from 2,000,000; the shipped ICM net's spots are 0-99), 8 threads each.
#   bash data.sh MINUTES WORKERS_FGS WORKERS_ICM      (from the checkout, BIN and OUT set)
set -u
stop=$(( $(date +%s) + $1 * 60 ))
t0=$(date +%s)
for w in $(seq 0 $(( $2 - 1 ))); do
  THETA_THREADS=8 LEAFNET_STOP_AT=$stop LEAFNET_FGS=1 LEAFNET_OFFSET=${FGS_OFFSET:-3100000} LEAFNET_WORKER=$w LEAFNET_WORKERS=$2 \
    $BIN/leafnet_data $OUT/data_fgs_w$w.jsonl 100000 > $OUT/data_fgs_w$w.log 2>&1 &
done
for w in $(seq 0 $(( $3 - 1 ))); do
  THETA_THREADS=8 LEAFNET_STOP_AT=$stop LEAFNET_ICM=1 LEAFNET_OFFSET=${ICM_OFFSET:-2000000} LEAFNET_WORKER=$w LEAFNET_WORKERS=$3 \
    $BIN/leafnet_data $OUT/data_icm_w$w.jsonl 100000 > $OUT/data_icm_w$w.log 2>&1 &
done
wait
echo "fgs $(cat $OUT/data_fgs_w*.jsonl 2>/dev/null | wc -l) spots, icm $(cat $OUT/data_icm_w*.jsonl 2>/dev/null | wc -l) spots in $(( $(date +%s) - t0 )) s"
