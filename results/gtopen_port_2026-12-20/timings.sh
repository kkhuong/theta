#!/bin/bash
# The timings of results/gtopen_port_2026-12-20 (run under scripts/bench.sh lock --quiet). BIN: the release examples.
set -u
BIN=${BIN:-/Users/kkhuong/Code/.theta-target-b/release/examples}
OUT=${OUT:-$(dirname "$0")/raw}
mkdir -p "$OUT"
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg)"
# Item 2: the breadth-first kernel's terminals, term_tg (GPU_PS=0) against term_ps (default), alternating, 3 rounds.
for rep in 1 2 3; do
  for spot in river river_big turn flop; do
    it=200; [ $spot = flop ] && it=40
    for ps in 0 1; do
      echo "== item2 rep $rep $spot GPU_PS=$ps"
      ONLY=gpu GPU_PS=$ps "$BIN/gpu_bench" $spot $it
    done
  done
done
# The subtree kernel (what auto runs on rivers and turns over 64 hands), for reference: unchanged.
for spot in river river_big turn; do
  echo "== subtree $spot"
  ONLY=gpu GPU_SUBTREE=1 "$BIN/gpu_bench" $spot 200
done
# Item 3: set-up time of 6 solves in a row in one process (what keeping the GPU set-up between flops could save).
# The run in raw/timings.txt also toggled THETA_GPU_PIPELINES, a compile cache that was measured and dropped.
for spot in turn flop; do
  echo "== item3 $spot levels"
  ONLY=gpu GPU_BUILDS=6 "$BIN/gpu_bench" $spot 2 | grep set-up
  echo "== item3 $spot subtree"
  ONLY=gpu GPU_SUBTREE=1 GPU_BUILDS=6 "$BIN/gpu_bench" $spot 2 | grep set-up
done
# Item 1: paired and trips flops, the reduced (suit-isomorphic) tree against the full one, CPU, 40 iterations.
echo "== item1"
/usr/bin/time -l "$BIN/iso_bench" 40 2>&1 | grep -E "^[0-9A-Za-z]+:|maximum resident"
} 2>&1 | tee "$OUT/timings.txt"
