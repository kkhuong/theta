#!/bin/bash
# The Mac A/B of CubeCL's unchecked launch (THETA_CUBECL_UNCHECKED=1): cc_metal and cc_auto checked and unchecked
# against the native Metal subtree kernel, f32 only, 3 repeats rotated, each run a fresh process. No ante.
B=$1; O=$2; : > "$O"
it() { case $1 in river_polar) echo 5000;; river) echo 1000;; river_big) echo 300;; river_wide) echo 300;; turn) echo 100;; esac; }
V=("metal_sub 0" "cc_metal 0" "cc_metal 1" "cc_auto 1" "wgpu 0")
{ date; uptime; } > "$O.machine"
for s in river river_big river_wide river_polar turn; do for st in f32 li; do for rep in 1 2 3; do
  k=$(( (rep - 1) % ${#V[@]} )); order=("${V[@]:k}" "${V[@]:0:k}")
  for v in "${order[@]}"; do set -- $v
    THETA_CUBECL_UNCHECKED=$2 "$B" $s $(it $s) plain $st $1 2>/dev/null | grep '^RESULT' | sed "s/^RESULT //; s/}\$/,\"rep\":$rep,\"unchecked\":$2}/" >> "$O"
  done
done; done; done
{ date; uptime; } >> "$O.machine"
