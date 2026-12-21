#!/usr/bin/env bash
# Warm-start variants on one flop (iteration counts are the same bits on any thread count), niced, 2 threads,
# beside the six-flop report; stops itself if swap grows by 500 MB.
cd "$(dirname "$0")"
swap() { sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9.]+)M.*/\1/'; }
s0=$(swap)
run() { # name req env...
  local name=$1 req=$2; shift 2
  env THETA_CACHE=off "$@" nice -n 19 ./theta-new call postflop_best_size @$req --json > var_$name.json 2> var_$name.log &
  local pid=$!
  while kill -0 $pid 2>/dev/null; do
    if [ "$(echo "$(swap) - $s0 > 500" | bc)" = 1 ]; then echo "swap guard: killed" >> var_$name.log; kill $pid; fi
    sleep 10
  done
  echo "$name done $(date +%T)" >> variants.log
}
run cold v_cold.json
run warm03 v_warm.json
run warm1sums v_warm.json THETA_WARM_WEIGHT=1 THETA_WARM_SUMS=1
