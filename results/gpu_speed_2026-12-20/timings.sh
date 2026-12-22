#!/bin/bash
# Breadth-first vs subtree Metal kernel on a spread of rivers and turns (results/gpu_speed_2026-12-20): ms per
# iteration and GPU bytes, medians of REPS processes, the two kernels alternating; ISO=1 (the suit-isomorphic tree, as
# postflop_solve builds it for the GPU). gpu_bench's spots: BB defend vs BTN open, pot 1000 chips, stack 2000, no ante;
# small menu 33 / 75 % + all-in, cap 2; big menu 25 / 33 / 50 / 75 / 100 / 150 % + all-in, raises 50 / 100 % + all-in,
# cap 3; wide = every hand for both. Run under scripts/bench.sh lock --quiet.
#   BIN=.../release/examples bash timings.sh        (gpu_bench built --release --features gpu)
set -u
BIN=${BIN:?BIN: release examples folder with gpu_bench (--features gpu)}
REPS=${REPS:-3}
OUT=${OUT:-$(dirname "$0")/raw}; mkdir -p "$OUT"
RIVERS="Kh7d2c5s9h Kh9h5d2d7c Kh9h5h2c7d 7c7dAh2s9h"   # rainbow, two-tone, monotone flop, paired
TURNS="Kh7d2c5s Kh9h5d2d Kh9h5h2c 7c7dAh2s"
cases() {
  for st in f32 li compact; do
    for b in $RIVERS; do for m in small big; do echo "river $b $m narrow plain $st 200"; done; done
    for b in $TURNS; do echo "turn $b small narrow plain $st 100"; echo "turn $b big narrow plain $st 100"; done
    echo "river Kh7d2c5s9h small wide plain $st 200"
    echo "turn Kh7d2c5s small wide plain $st 40"
  done
  echo "turn Kh7d2c5s small narrow icm f32 100"
  echo "river Kh7d2c5s9h small narrow icm f32 200"
}
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg); swap $(sysctl -n vm.swapusage)"
for rep in $(seq 1 $REPS); do
  cases | while read -r spot board menu ranges payoff st it; do
    order="levels subtree"; [ $((rep % 2)) = 0 ] && order="subtree levels"
    for k in $order; do
      echo "== rep $rep $spot $board $menu $ranges $payoff $st $k"
      sub=0; [ $k = subtree ] && sub=1
      env ONLY=gpu ISO=1 BOARD=$board MENU=$menu RANGES=$ranges GPU_SUBTREE=$sub "$BIN/gpu_bench" $spot $it $payoff $st 2>&1 | grep -v "layouts"
    done
  done
done
} 2>&1 | tee "$OUT/timings.txt"
