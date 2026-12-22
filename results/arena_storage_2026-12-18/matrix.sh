#!/bin/bash
# The memory matrix of results/arena_storage_2026-12-18: every spot in every storage it fits, one process each
# (mem.sh, 11 threads), for each build given; answers kept in OUTDIR for the bit-for-bit comparison (same.sn).
#   matrix.sh OUT_TSV OUTDIR LABEL=THETA_BIN [LABEL=THETA_BIN ...]
OUT=$1; ANS=$2; shift 2; BUILDS="$*"
HERE=$(cd "$(dirname "$0")" && pwd)
for spec in "river f32 100" "river 16bit 100" "river low_memory 100" "river compact 100" \
            "turn f32 60" "turn 16bit 60" "turn low_memory 60" "turn compact 60" \
            "flop_small f32 5" "flop_small 16bit 5" "flop_small low_memory 5" "flop_small compact 5" \
            "flop_light compact 3"; do
  set -- $spec; spot=$1; st=$2; it=$3
  for lb in $BUILDS; do
    label=${lb%%=*}; bin=${lb#*=}
    OUTDIR=$ANS "$HERE/mem.sh" "$bin" "$label" "$spot" "$st" "$it" | tee -a "$OUT"
  done
done
