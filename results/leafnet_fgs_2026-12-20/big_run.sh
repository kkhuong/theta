#!/bin/bash
# The big training-data run for the tournament net (README "Plan: the big data run"). NOT RUN: it waits for the owner's
# go-ahead on the budget. Launches PODS Runpod cpu3c-32 pods, two at a time (the account's 64-vCPU limit). Each pod
# runs data.sh for 100 minutes in the cheap layout of results/datagen_fast_2026-12-20 (16 FGS + 16 ICM workers x 1
# thread; the old layout was 2 + 2 x 8), then collect.sh fetches its results into pod_bigK/ and terminates it. The
# first pod spends its first 15 minutes in the old layout (data.sh CALIBRATE=15) so the speed-up is measured on the
# pod's own host: pod_big1/layout.txt. pod.sh refuses any launch that would take the ledger past $15.
#   bash results/leafnet_fgs_2026-12-20/big_run.sh PODS      (from theta/, on the Mac, after theta-leafnet-fgs and
#   theta-datagen-fast are merged)
# Cost (results/datagen_fast_2026-12-20 README, "Cost"): 550 spots per pod-hour of data before; about 590 with the exact
# check savings alone, about 710 expected with the one-thread layout as well (to be confirmed by pod_big1/layout.txt).
# Each pod books 135 minutes and is billed about 108 (setup, build, 100 minutes of data, fetch) at $0.96/h, $1.73:
#   expected (710/h, ~1,180 spots a pod): 3 pods ~ 3,500 spots ~ $5.20; 5 pods ~ 5,900 spots ~ $8.65
# Then train and check:
#   BIN=... bash results/leafnet_fgs_2026-12-20/train.sh results/leafnet_fgs_2026-12-20/train_v3 v3
set -u
D=results/leafnet_fgs_2026-12-20
PODS=${1:?PODS}
# Main has the code once the branch is merged: no patch (PATCH_BASE = PATCH_TO = local main).
export PATCH_BASE=$(git rev-parse main) PATCH_TO=$(git rev-parse main)
lane() { # pod numbers, one after another
  for k in "$@"; do
    cal=""; [ "$k" = 1 ] && cal="CALIBRATE=15"
    run="$cal FGS_OFFSET=$((4000000 + k * 100000)) ICM_OFFSET=$((5000000 + k * 100000)) bash $D/data.sh 100 16 16 1"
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
