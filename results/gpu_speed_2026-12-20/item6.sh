#!/bin/bash
# Item 6 (GPU kernel speed beyond routing; results/gpu_speed_2026-12-20): where the breadth-first Metal kernel's time goes
# (GPU_PROFILE=1: GPU seconds per phase, reaches / terminals / values, each phase in its own command buffer) and its
# threadgroup width along the hands (GPU_TGW 32 / 64 / 128 / 256; 64 is the default), regret matching fused into the
# values pass (GPU_FUSE=1, f32 with sums only; li and compact ignore it), medians of REPS processes,
# ISO=1, the same spots as timings.sh (no ante, pot 1000 chips). Run under scripts/bench.sh lock --quiet.
#   BIN=.../release/examples bash item6.sh
set -u
BIN=${BIN:?BIN: release examples folder with gpu_bench (--features gpu)}
REPS=${REPS:-3}
OUT=${OUT:-$(dirname "$0")/raw}; mkdir -p "$OUT"
cases() {
  echo "river Kh7d2c5s9h small narrow f32 200"
  echo "river Kh7d2c5s9h big narrow f32 200"
  echo "river Kh7d2c5s9h small wide f32 200"
  echo "turn Kh7d2c5s small narrow f32 100"
  echo "turn Kh9h5d2d big narrow f32 60"
  echo "turn Kh7d2c5s small narrow li 100"
  echo "turn Kh7d2c5s small narrow compact 100"
  echo "flop Kh7d2c small narrow f32 20"
}
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg)"
for rep in $(seq 1 $REPS); do
  cases | while read -r spot board menu ranges st it; do
    echo "== rep $rep $spot $board $menu $ranges $st profile"
    env ONLY=gpu ISO=1 BOARD=$board MENU=$menu RANGES=$ranges GPU_PROFILE=1 "$BIN/gpu_bench" $spot $it plain $st 2>&1 | grep -v layouts
    echo "== rep $rep $spot $board $menu $ranges $st fuse"
    env ONLY=gpu ISO=1 BOARD=$board MENU=$menu RANGES=$ranges GPU_FUSE=1 "$BIN/gpu_bench" $spot $it plain $st 2>&1 | grep -v layouts
    for w in 32 64 128 256; do
      echo "== rep $rep $spot $board $menu $ranges $st tgw$w"
      env ONLY=gpu ISO=1 BOARD=$board MENU=$menu RANGES=$ranges GPU_TGW=$w "$BIN/gpu_bench" $spot $it plain $st 2>&1 | grep -v layouts
    done
  done
done
} 2>&1 | tee "$OUT/item6.txt"
