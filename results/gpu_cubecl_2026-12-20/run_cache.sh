#!/bin/bash
# The Mac A/B of the node / layout caching (branch theta-cubecl-cache): the native Metal subtree kernel (metal_sub) vs
# CubeCL's native Metal runtime (cc_metal) with the plane sweep, without and with the cache (THETA_CUBECL_CACHE), and
# the WGSL-style sweep with the cache; every spot and storage, 3 repeats rotated. Checked launches (MSL's checks are
# free). No ante. Run under `scripts/bench.sh lock --quiet`:
#   BENCH_ANYTIME=1 scripts/bench.sh lock --quiet -- bash results/gpu_cubecl_2026-12-20/run_cache.sh BIN OUT.jsonl
B=$1; O=$2; : > "$O"
it() { case $1 in river_polar) echo 5000;; river) echo 1000;; river_big) echo 300;; river_wide) echo 300;; turn) echo 100;; esac; }
V=("metal_sub 1 1" "cc_metal 1 0" "cc_metal 1 1" "cc_metal 0 1")
{ date; uptime; } > "$O.machine"
for s in river river_big river_wide river_polar turn; do for st in f32 li; do for rep in 1 2 3; do
  k=$(( (rep - 1) % ${#V[@]} )); order=("${V[@]:k}" "${V[@]:0:k}")
  for v in "${order[@]}"; do set -- $v
    THETA_CUBECL_PLANE=$2 THETA_CUBECL_CACHE=$3 "$B" $s $(it $s) plain $st $1 2>/dev/null | grep '^RESULT' | sed "s/^RESULT //; s/}\$/,\"rep\":$rep,\"plane\":$2,\"cache\":$3}/" >> "$O"
  done
done; done; done
{ date; uptime; } >> "$O.machine"
