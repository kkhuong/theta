#!/bin/bash
# Node locks on the GPU vs the CPU (results/gpu_parity_2026-12-21): ms per iteration of the same locked game on the
# CPU (11 threads), the breadth-first Metal kernel (`levels`, what the router runs on rivers, turns and flops) and the
# subtree kernel, for LOCKS=0 (no lock), 1 (postflop_lock's frequency lock: OOP's root checks 30 %, IP after the check
# always checks, every hand the same row) and combo (OOP's root locked for every other combo). Medians of REPS
# processes, paths alternating; ISO=1 (the reduced tree, as postflop_solve builds it). gpu_bench's spots: BB defend vs
# BTN open, pot 1000 chips, stack 2000, no ante; small menu 33 / 75 % + all-in, cap 2; big menu 25-150 % + all-in,
# raises 50 / 100 % + all-in, cap 3; wide = every hand for both. Run under scripts/bench.sh lock --quiet.
#   BIN=.../release/examples bash timings.sh        (gpu_bench built --release --features gpu)
set -u
BIN=${BIN:?BIN: release examples folder with gpu_bench (--features gpu)}
REPS=${REPS:-3}
OUT=${OUT:-$(dirname "$0")/raw}; mkdir -p "$OUT"
cases() {
  for st in f32 li; do
    echo "river Kh7d2c5s9h small narrow $st 200"
    echo "river Kh7d2c5s9h big narrow $st 200"
    echo "river Kh9h5d2d7c small narrow $st 200"
    echo "river Kh7d2c5s9h small wide $st 200"
    echo "turn Kh7d2c5s small narrow $st 100"
    echo "turn Kh7d2c5s big narrow $st 60"
    echo "turn Kh9h5d2d small narrow $st 100"
    echo "turn Kh7d2c5s small wide $st 40"
    echo "flop Kh7d2c small narrow $st 20"
  done
}
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg); swap $(sysctl -n vm.swapusage)"
for rep in $(seq 1 $REPS); do
  cases | while read -r spot board menu ranges st it; do
    for lk in 0 1 combo; do
      order="cpu levels subtree"; [ $((rep % 2)) = 0 ] && order="subtree levels cpu"
      for k in $order; do
        echo "== rep $rep $spot $board $menu $ranges $st $lk $k"
        only=gpu; [ $k = cpu ] && only=cpu
        sub=0; [ $k = subtree ] && sub=1
        env ONLY=$only ISO=1 LOCKS=$lk BOARD=$board MENU=$menu RANGES=$ranges GPU_SUBTREE=$sub "$BIN/gpu_bench" $spot $it plain $st 2>&1 | grep -v "layouts\|^cut "
      done
    done
  done
done
} 2>&1 | tee "$OUT/timings.txt"
