#!/bin/sh
# E2/E3 timings (results/experiments_2026-12-14.md): each config in its own process (peak RSS
# per config), 3 rotated repeats after a warm-up, stop at 0.3 % pot. Run on an idle machine only
# (W23's leaf-net data generation paused with results/leafnet_2026-12-14/PAUSE).
#   scripts/timing.sh OUT_DIR SPOT EVERY "config1 config2 ..."
set -e
B=$(cd "$(dirname "$0")/../../.." && pwd)/target-exp/release/examples/exp_bench
out=$1; spot=$2; every=$3; configs=$4
mkdir -p "$out"
f="$out/timing_$spot.tsv"
echo "spot	config	rep	iter_0.3	secs_0.3	maxrss_mb	load" > "$f"
first=$(echo $configs | awk '{print $1}')
THETA_EXP_STOP=0.3 $B $spot $first 2000 $every > /dev/null 2>&1   # warm-up
for rep in 1 2 3; do
  set -- $configs
  n=$#; k=$(( (rep - 1) % n ))
  # rotate
  i=0; rot=""
  for c in $configs; do if [ $i -ge $k ]; then rot="$rot $c"; fi; i=$((i+1)); done
  i=0; for c in $configs; do if [ $i -lt $k ]; then rot="$rot $c"; fi; i=$((i+1)); done
  for c in $rot; do
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    /usr/bin/time -l sh -c "THETA_EXP_STOP=0.3 $B $spot $c 2000 $every 2>/dev/null" > "$out/.timing_out" 2> "$out/.timing_err"
    line=$(grep "^$spot" "$out/.timing_out" | tail -1)
    rss=$(awk '/maximum resident set size/ {printf "%.0f", $1/1048576}' "$out/.timing_err")
    it=$(echo "$line" | cut -f4); secs=$(echo "$line" | cut -f5)
    echo "$spot	$c	$rep	$it	$secs	$rss	$load" | tee -a "$f"
  done
done
