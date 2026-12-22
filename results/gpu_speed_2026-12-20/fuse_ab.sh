#!/bin/bash
# Item 6's merge decision (results/gpu_speed_2026-12-20): regret matching fused into the values pass (GPU_FUSE=1) vs
# its own rm pass, breadth-first kernel, f32 with sums (the only storage it applies to), alternating, REPS processes,
# plus one per-phase profile per case. No ante; pot 1000 chips. Under scripts/bench.sh lock --quiet:
#   BIN=.../release/examples bash fuse_ab.sh      -> raw/fuse_ab.txt; summary: snake item6_summary.py raw/fuse_ab.txt
set -u
BIN=${BIN:?BIN: release examples folder with gpu_bench (--features gpu)}
REPS=${REPS:-5}
OUT=${OUT:-$(dirname "$0")/raw}; mkdir -p "$OUT"
cases() {
  echo "river Kh7d2c5s9h big narrow f32 400"
  echo "river Kh7d2c5s9h small wide f32 400"
  echo "turn Kh7d2c5s small narrow f32 100"
  echo "turn Kh9h5d2d big narrow f32 60"
  echo "flop Kh7d2c small narrow f32 20"
}
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg)"
cases | while read -r spot board menu ranges st it; do
  echo "== rep 0 $spot $board $menu $ranges $st profile"
  env ONLY=gpu ISO=1 BOARD=$board MENU=$menu RANGES=$ranges GPU_PROFILE=1 "$BIN/gpu_bench" $spot $it plain $st 2>&1 | grep -v layouts
done
for rep in $(seq 1 $REPS); do
  cases | while read -r spot board menu ranges st it; do
    for v in tgw64 fuse; do
      echo "== rep $rep $spot $board $menu $ranges $st $v"
      f=0; [ $v = fuse ] && f=1
      env ONLY=gpu ISO=1 BOARD=$board MENU=$menu RANGES=$ranges GPU_FUSE=$f "$BIN/gpu_bench" $spot $it plain $st 2>&1 | grep -v layouts
    done
  done
done
} 2>&1 | tee "$OUT/fuse_ab.txt"
