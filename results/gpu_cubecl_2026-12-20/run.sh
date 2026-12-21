#!/bin/bash
# The Mac timings of results/gpu_cubecl_2026-12-20 (run under `scripts/bench.sh lock --quiet -- bash run.sh BENCH OUT`):
# every spot x storage, 3 repeats with the GPU paths rotated each repeat, the CPU once; each run a fresh process.
# BENCH: cubecl_bench built with --features gpu,gpu-wgpu,gpu-cubecl,gpu-cubecl-msl,gpu-cubecl-metal. No ante.
B=$1; O=$2; : > "$O"
it() { case $1 in river_polar) echo 5000;; river) echo 1000;; river_big) echo 300;; river_wide) echo 300;; turn) echo 100;; esac; }
PATHS=(metal_sub wgpu cc_metal cc_auto cc_wgsl)
{ date; uptime; sysctl vm.swapusage; } > "$O.machine"
for s in river river_big river_wide river_polar turn; do for st in f32 li; do
  for rep in 1 2 3; do
    k=$(( (rep - 1) % ${#PATHS[@]} )); order=("${PATHS[@]:k}" "${PATHS[@]:0:k}")
    [ $rep = 1 ] && order+=(cpu)
    for p in "${order[@]}"; do
      "$B" $s $(it $s) plain $st $p 2>/dev/null | grep '^RESULT' | sed "s/^RESULT //; s/}\$/,\"rep\":$rep}/" >> "$O"
    done
  done
done; done
{ date; uptime; } >> "$O.machine"
