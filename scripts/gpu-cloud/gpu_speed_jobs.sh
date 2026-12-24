#!/usr/bin/env bash
# The profile's runs (gpu_speed_session.sh; results/gpu_speed_2026-12-24): bash gpu_speed_jobs.sh OUTDIR
set -uo pipefail
OUT=$1
BIN=${CARGO_TARGET_DIR:-/root/theta-target}/release/examples
run() { # NAME COMMAND...
  local n=$1; shift
  echo "== $n: $*"
  timeout 240 "$@" > "$OUT/$n.txt" 2>&1 || echo "status $?" >> "$OUT/$n.txt"
  cut -c1-330 "$OUT/$n.txt" | tail -25
}
for s in river_polar river river_big river_wide turn turn_big; do
  UNITS=8,32,64,128,256,512,1024 run "hu_$s" "$BIN/gpu_profile" "$s" setup solve cpu chunks parts variants
done
UNITS=256,1024,4096 REPS=3 SOLVES=1 run hu_flop "$BIN/gpu_profile" flop setup solve cpu parts variants
UNITS=1024,4096 REPS=1 SOLVES=1 BITS=0 TARGET=1 run hu_flop_real "$BIN/gpu_profile" flop_real setup solve cpu parts variants
for s in river turn flop label; do
  n=5; [ "$s" = river ] && n=300; [ "$s" = turn ] && n=60
  PROFILE=1 CPU1=0 run "3way_$s" "$BIN/gpu3_cubecl_bench" "$s" "$n" 3
  PROFILE=1 CPU=0 THETA_GPU3_DF=0 run "3way_${s}_f32" "$BIN/gpu3_cubecl_bench" "$s" "$n" 3
done
# Registers and spills of the kernels (a fresh process each: the driver's cache of the runs above also shows in the
# second compile's time).
gcc -O1 -o /root/gpu_ptx_info "$(dirname "$0")/gpu_ptx_info.c" -ldl
for s in river turn; do
  mkdir -p "/root/ptx/$s"
  CUBECL_CUDA_DUMP_PTX=/root/ptx/$s REPS=1 MS=5 BITS=0 run "ptx_run_$s" "$BIN/gpu_profile" "$s" setup variants parts
  run "ptx_info_$s" bash -c "/root/gpu_ptx_info /root/ptx/$s/*"
  tar -C /root/ptx -cf - "$s" | xz -T0 > "$OUT/ptx_$s.tar.xz"
done
CUBECL_CUDA_DUMP_PTX=/root/ptx/3way PROFILE=1 CPU=0 run ptx_run_3way "$BIN/gpu3_cubecl_bench" turn 5 1
run ptx_info_3way bash -c "/root/gpu_ptx_info /root/ptx/3way/*"
