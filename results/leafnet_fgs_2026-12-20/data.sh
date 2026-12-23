#!/bin/bash
# Training data for the tournament net on a Runpod CPU pod (README "Step 2"): MINUTES of leafnet_data, half the
# workers under FGS payoffs (LEAFNET_FGS=1, depth 2: spot numbers from FGS_OFFSET, default 3,100,000) and half under
# ICM payoffs (LEAFNET_ICM=1: from ICM_OFFSET, default 2,000,000; the shipped ICM net's spots are 0-99), THREADS
# solver threads per worker.
#   bash data.sh MINUTES WORKERS_FGS WORKERS_ICM [THREADS]      (from the checkout, BIN and OUT set)
#
# Layout (results/datagen_fast_2026-12-20 "Thread layout"): default THREADS=1, one worker per vCPU (big_run.sh: 16 FGS
# + 16 ICM on a 32-vCPU pod): no thread ever waits on another solve's synchronisation, and the serial parts of a spot
# (FGS curve set-up, tree build, reading the results) no longer idle 7 of 8 threads. The old layout was 2 + 2 workers x
# 8 threads. Labels are bit-identical either way (same solves, same stopping rule, 2 % of the pot or 60 iterations;
# checked on 12 spots and 17 pod spots); only the time per spot changes.
# Memory: a worker peaks at about 1.1 GB (SPR up to 15), so MAX_WORKERS (default: memory in GB x 10 / 16, 40 on a
# 64 GB pod) caps WORKERS_FGS + WORKERS_ICM, taking from the larger half first.
# CALIBRATE=M (big_run.sh sets it on its first pod): first M minutes in the old layout (2 + 2 workers x 8 threads, spot
# numbers OFFSET + 90,000 on, so they never collide with the main phase's), then the rest in the asked layout; both
# phases' spots per hour go to $OUT/layout.txt. Both phases' spots are valid training data.
set -u
threads=${4:-1}
mem_gb=$(awk '/MemTotal/ { printf "%d", $2 / 1048576 }' /proc/meminfo 2>/dev/null)
mem_gb=${mem_gb:-64}
max=${MAX_WORKERS:-$(( mem_gb * 10 / 16 ))}
wf=$2 wi=$3
while [ $(( wf + wi )) -gt "$max" ] && [ $(( wf + wi )) -gt 2 ]; do
  if [ "$wf" -ge "$wi" ]; then wf=$(( wf - 1 )); else wi=$(( wi - 1 )); fi
done
fo=${FGS_OFFSET:-3100000} io=${ICM_OFFSET:-2000000}
phase() { # TAG MINUTES WF WI THREADS FGS_OFFSET ICM_OFFSET: one phase of workers, waits for them; prints spots/hour
  local tag=$1 stop=$(( $(date +%s) + $2 * 60 )) t0=$(date +%s)
  for w in $(seq 0 $(( $3 - 1 ))); do
    THETA_THREADS=$5 LEAFNET_STOP_AT=$stop LEAFNET_FGS=1 LEAFNET_OFFSET=$6 LEAFNET_WORKER=$w LEAFNET_WORKERS=$3 \
      $BIN/leafnet_data $OUT/data_fgs${tag}_w$w.jsonl 100000 > $OUT/data_fgs${tag}_w$w.log 2>&1 &
  done
  for w in $(seq 0 $(( $4 - 1 ))); do
    THETA_THREADS=$5 LEAFNET_STOP_AT=$stop LEAFNET_ICM=1 LEAFNET_OFFSET=$7 LEAFNET_WORKER=$w LEAFNET_WORKERS=$4 \
      $BIN/leafnet_data $OUT/data_icm${tag}_w$w.jsonl 100000 > $OUT/data_icm${tag}_w$w.log 2>&1 &
  done
  # A worker's exit code 3 means too many of its spots failed (leafnet_data's Tally); any other failure counts too.
  local p; for p in $(jobs -p); do wait "$p" || echo "worker pid $p of phase '${tag:-main}': exit $?" >> $OUT/FAILED; done
  local n=$(cat $OUT/data_fgs${tag}_w*.jsonl $OUT/data_icm${tag}_w*.jsonl 2>/dev/null | wc -l) s=$(( $(date +%s) - t0 ))
  echo "phase '${tag:-main}': $3 FGS + $4 ICM workers x $5 threads: $n spots in $s s = $(( n * 3600 / (s > 0 ? s : 1) )) spots/hour"
}
echo "data.sh: $wf FGS + $wi ICM workers x $threads threads (memory ${mem_gb} GB, cap $max workers), $1 minutes"
t0=$(date +%s)
main=$1
rm -f $OUT/FAILED
if [ -n "${CALIBRATE:-}" ]; then
  phase _cal "$CALIBRATE" 2 2 8 $(( fo + 90000 )) $(( io + 90000 )) | tee -a $OUT/layout.txt
  main=$(( $1 - ($(date +%s) - t0) / 60 ))
fi
phase "" "$main" $wf $wi $threads $fo $io | tee -a $OUT/layout.txt
echo "fgs $(cat $OUT/data_fgs*_w*.jsonl 2>/dev/null | wc -l) spots, icm $(cat $OUT/data_icm*_w*.jsonl 2>/dev/null | wc -l) spots in $(( $(date +%s) - t0 )) s"
if [ -s $OUT/FAILED ] || ls $OUT/data_*.skipped >/dev/null 2>&1; then
  echo "ERROR: spots were skipped or workers failed: $(cat $OUT/data_*.skipped 2>/dev/null | wc -l) skipped"; cat $OUT/FAILED 2>/dev/null
  [ -s $OUT/FAILED ] && exit 3
fi
exit 0
