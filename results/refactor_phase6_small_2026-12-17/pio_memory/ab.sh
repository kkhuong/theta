#!/bin/bash
# The Pio walks' footprint before / after the slot lock change (refactor phase 6, item 6): theta-upi on
# tools/upi-harness/scripts/flop_srp.upi (K72r, `auto` = v4_small, 20 steps; no ante), the two builds alternating,
# REPS each, under /usr/bin/time -l. Run under the benchmark lock (scripts/bench.sh lock -- ab.sh ...).
#
#   ab.sh BEFORE_THETA_UPI AFTER_THETA_UPI OUT_DIR [REPS]
set -u
B=$1; A=$2; OUT=$3; REPS=${4:-2}
HERE=$(cd "$(dirname "$0")" && pwd)
SCRIPT=$HERE/../../../tools/upi-harness/scripts/flop_srp.upi
mkdir -p "$OUT"
export THETA_CACHE=off THETA_TUNE=off
[ -f "$OUT/runs.tsv" ] || printf 'side\trep\twall_s\tcpu_s\trss_bytes\tfootprint_bytes\tload\n' > "$OUT/runs.tsv"
for r in $(seq 1 "$REPS"); do
  if [ $((r % 2)) = 1 ]; then order="before after"; else order="after before"; fi
  for side in $order; do
    if [ $side = before ]; then bin=$B; else bin=$A; fi
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    (cd "$OUT" && /usr/bin/time -l "$bin" < "$SCRIPT" > "$side.$r.out" 2> "$side.$r.time")
    t=$OUT/$side.$r.time
    printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\n" "$side" "$r" "$(awk '/ real /{print $1}' "$t")" "$(awk '/ real /{print $3 + $5}' "$t")" \
      "$(awk '/maximum resident set size/{print $1}' "$t")" "$(awk '/peak memory footprint/{print $1}' "$t")" "$load" | tee -a "$OUT/runs.tsv"
  done
done
