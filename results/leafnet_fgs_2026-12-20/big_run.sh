#!/bin/bash
# The big training-data run for the tournament net (README "Plan: the big data run"). NOT RUN: it waits for Kevin's
# go-ahead on the budget. Launches PODS Runpod cpu3c-32 pods, two at a time (the account's 64-vCPU limit). Each pod
# runs data.sh for 100 minutes (2 FGS + 2 ICM workers x 8 threads, about 900-1,000 spots), then collect.sh fetches
# its results into pod_bigK/ and terminates it. pod.sh refuses any launch that would take the ledger past $15.
#   bash results/leafnet_fgs_2026-12-20/big_run.sh PODS      (from theta/, on the Mac, after theta-leafnet-fgs is merged)
# 3 pods give about 3,000 spots for about $6 (135 min booked, about 120 used, at $0.96/h each); 5 pods about 5,000
# for about $10. Then train and check:
#   BIN=... bash results/leafnet_fgs_2026-12-20/train.sh results/leafnet_fgs_2026-12-20/train_v3 v3
set -u
D=results/leafnet_fgs_2026-12-20
PODS=${1:?PODS}
# Main has the code once the branch is merged: no patch (PATCH_BASE = PATCH_TO = local main).
export PATCH_BASE=$(git rev-parse main) PATCH_TO=$(git rev-parse main)
lane() { # pod numbers, one after another
  for k in "$@"; do
    run="FGS_OFFSET=$((4000000 + k * 100000)) ICM_OFFSET=$((5000000 + k * 100000)) bash $D/data.sh 100 2 2"
    id=$($D/pod/pod.sh launch "leafnet-big$k" 135 cpu3c 32 "$run" leafnet_data) || { echo "pod $k: $id"; return 1; }
    echo "pod $k: $id"
    bash $D/pod/collect.sh "$id" "$D/pod_big$k" "big$k" || echo "pod $k: collect failed, results stay on $id until its watchdog"
  done
}
odd=(); even=()
for k in $(seq 1 "$PODS"); do if [ $((k % 2)) = 1 ]; then odd+=("$k"); else even+=("$k"); fi; done
lane "${odd[@]}" > "$D/big_lane1.log" 2>&1 &
[ ${#even[@]} -gt 0 ] && { sleep 60; lane "${even[@]}" > "$D/big_lane2.log" 2>&1 & }
wait
cat $D/pod_big*/data_*.jsonl 2>/dev/null | wc -l | xargs echo "spots collected:"
