#!/bin/bash
# GPU on the suit-isomorphic (reduced) tree vs the full tree (results/gtopen_port_2026-12-20, "GPU suit symmetry"):
# per kernel and spot, ms per iteration and GPU bytes, ISO=0 (full tree, the path before) vs ISO=1, alternating, 3 rounds.
set -u
BIN=${BIN:-/Users/kkhuong/Code/.theta-target-b/release/examples}
OUT=${OUT:-$(dirname "$0")/raw}
mkdir -p "$OUT"
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg)"
for rep in 1 2 3; do
  for spot in flop_paired flop_trips turn_twotone; do
    it=40; [ $spot = turn_twotone ] && it=200
    for kern in levels subtree; do
      for iso in 0 1; do
        echo "== rep $rep $spot $kern ISO=$iso"
        if [ $kern = subtree ]; then ONLY=gpu ISO=$iso GPU_SUBTREE=1 "$BIN/gpu_bench" $spot $it; else ONLY=gpu ISO=$iso "$BIN/gpu_bench" $spot $it; fi 2>&1 | grep -v "^cut\|layouts"
      done
    done
  done
done
for li in f32 li; do
  for spot in flop_paired turn_twotone; do
    for iso in 0 1; do
      echo "== $li $spot levels ISO=$iso"
      ONLY=gpu ISO=$iso "$BIN/gpu_bench" $spot 40 plain $li 2>&1 | grep -v "layouts"
    done
  done
done
} 2>&1 | tee "$OUT/timings_iso.txt"
