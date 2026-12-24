#!/usr/bin/env bash
# The runs of a GPU speed session (gpu_speed_session.sh; results/gpu_speed_2026-12-24): bash gpu_speed_jobs.sh OUTDIR
# Stage 2: the walk without recursion, the tiered cut against fixed unit targets (UNITS: the cut before it, one top walk) and narrower workgroups.
# Stage 1, the profile of the kernel before any change, is this file at f0c4e950.
set -uo pipefail
OUT=$1
BIN=${CARGO_TARGET_DIR:-/root/theta-target}/release/examples
run() { # NAME COMMAND...
  local n=$1; shift
  echo "== $n: $*"
  timeout 240 "$@" > "$OUT/$n.txt" 2>&1 || echo "status $?" >> "$OUT/$n.txt"
  cut -c1-330 "$OUT/$n.txt" | tail -25
}
export REPS=3 MS=100
for s in river_polar river river_big river_wide turn turn_big; do
  UNITS=256 TIERS=4:8,8:8,16:16,32:16,64:32 run "s2_$s" "$BIN/gpu_profile" "$s" variants parts
done
UNITS=256 TIERS=2:8,8:8,16:16,48:32 run s2_flop "$BIN/gpu_profile" flop variants parts
REPS=1 BITS=0 WARM=10 ONLY=default,flat,tg256,flat_tg256 run s2_flop_real "$BIN/gpu_profile" flop_real variants
gcc -O1 -o /root/gpu_ptx_info "$(dirname "$0")/gpu_ptx_info.c" -ldl
for k in default flat flat_tg256; do
  CUBECL_CUDA_DUMP_PTX=/root/ptx/$k REPS=1 MS=5 BITS=0 ONLY=$k WARM=1 run "ptx_run_$k" "$BIN/gpu_profile" turn_big variants
  run "ptx_info_$k" bash -c "/root/gpu_ptx_info /root/ptx/$k/*"
done
