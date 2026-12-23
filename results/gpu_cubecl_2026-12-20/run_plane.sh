#!/bin/bash
# The Mac A/B of the plane (simdgroup) sweep (THETA_CUBECL_PLANE=1, the native Metal kernel's prefix sums in CubeCL):
# metal_sub vs cc_metal without and with it, unchecked and checked, every spot and storage, 3 repeats rotated. No ante.
B=$1; O=$2; : > "$O"
it() { case $1 in river_polar) echo 5000;; river) echo 1000;; river_big) echo 300;; river_wide) echo 300;; turn) echo 100;; esac; }
V=("metal_sub 0 0" "cc_metal 0 0" "cc_metal 1 0" "cc_metal 1 1")
{ date; uptime; } > "$O.machine"
for s in river river_big river_wide river_polar turn; do for st in f32 li; do for rep in 1 2 3; do
  k=$(( (rep - 1) % ${#V[@]} )); order=("${V[@]:k}" "${V[@]:0:k}")
  for v in "${order[@]}"; do set -- $v
    THETA_CUBECL_PLANE=$2 THETA_CUBECL_UNCHECKED=$3 "$B" $s $(it $s) plain $st $1 2>/dev/null | grep '^RESULT' | sed "s/^RESULT //; s/}\$/,\"rep\":$rep,\"plane\":$2,\"unchecked\":$3}/" >> "$O"
  done
done; done; done
{ date; uptime; } >> "$O.machine"
