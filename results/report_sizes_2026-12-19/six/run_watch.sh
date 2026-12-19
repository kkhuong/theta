#!/usr/bin/env bash
# run_watch.sh OUT REQ BIN: postflop_report with a swap watchdog (kill if swap grows by 1 GB); exits with the run.
out=$1 req=$2 bin=$3
swap() { sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9.]+)M.*/\1/'; }
s0=$(swap)
start=$(date +%s)
THETA_CACHE=off "$bin" call postflop_report @"$req" --json > "$out.json" 2> "$out.log" &
pid=$!
while kill -0 $pid 2>/dev/null; do
  s=$(swap)
  if [ "$(echo "$s - $s0 > 1024" | bc)" = 1 ]; then echo "watchdog: swap $s0 -> $s MB, killing" >> "$out.log"; kill $pid; fi
  sleep 30
done
wait $pid; rc=$?
echo "rc $rc seconds $(( $(date +%s) - start )) swap $s0 -> $(swap)" >> "$out.log"
