#!/bin/bash
# The compact storage before and after each lever (results/compact_river_2026-12-19): river, turn, two flops, one
# process each (mem.sh: /usr/bin/time -l, no-swap watchdog, 11 threads), builds alternating; answers kept in OUTDIR
# for the comparison (same.sn).
#   matrix.sh OUT_TSV OUTDIR LABEL=THETA_BIN [LABEL=THETA_BIN ...]
OUT=$1; ANS=$2; shift 2; BUILDS="$*"
HERE=$(cd "$(dirname "$0")" && pwd)
for spec in "river compact 100" "turn compact 60" "flop_small compact 5" "flop_light compact 3"; do
  set -- $spec; spot=$1; st=$2; it=$3
  for lb in $BUILDS; do
    label=${lb%%=*}; bin=${lb#*=}
    OUTDIR=$ANS "$HERE/mem.sh" "$bin" "$label" "$spot" "$st" "$it" | tee -a "$OUT"
  done
done
