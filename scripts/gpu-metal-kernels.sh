#!/usr/bin/env bash
# The two Metal kernels and the CPU on 2-way flops and turns: which should run where, now that the subtree kernel's cut has tiers
# (results/gpu_speed_2026-12-24/METAL.md). It measures; it changes no routing.
#
#   scripts/gpu-metal-kernels.sh [OUTDIR] [REPS]     (default results/gpu_speed_2026-12-24/raw/mac_kernels, 3 rotated runs a side)
#
# On an Apple silicon Mac, quiet, about 25 minutes (an estimate: never run). `levels` is the breadth-first kernel, today's choice for
# normal turns and flops. The CPU runs the new river code (THETA_RIVER_PHASES=1, off by default on Apple silicon until
# theta-cpu-speed-arm64-on lands; that branch's own tuning of it is not in this checkout unless it is merged).
set -euo pipefail
[ "$(uname -s)" = Darwin ] || { echo "gpu-metal-kernels.sh: needs a Mac (Metal)" >&2; exit 2; }
cd "$(dirname "$0")/.."
OUT=${1:-results/gpu_speed_2026-12-24/raw/mac_kernels}
REPS=${2:-3}
export THETA_RIVER_PHASES=1
mkdir -p "$OUT"
{ sysctl -n machdep.cpu.brand_string; sw_vers; git rev-parse HEAD; date -u; } > "$OUT/machine.txt"
cargo build --release --locked -p theta-postflop --features gpu --example gpu_bench
BIN=${CARGO_TARGET_DIR:-target}/release/examples/gpu_bench
: > "$OUT/iterations.txt"; : > "$OUT/solves.txt"

# Per iteration: dry, connected, two-tone, monotone, paired and trips flops, and the turns under four of them; half a pot, 2 and 8 pots
# behind (the pot is 1000).
for r in $(seq "$REPS"); do
  sides="cpu levels subtree"; [ $((r % 3)) = 2 ] && sides="levels subtree cpu"; [ $((r % 3)) = 0 ] && sides="subtree cpu levels"
  for board in Kh7d2c 6c5d4h 9h8h5d Ah9h5h KsKd5h 7c7d7h Kh7d2c5s 9h8h5d2c Ah9h5h2h KsKd5h2c; do
    spot=flop; iters=10; [ ${#board} = 8 ] && { spot=turn; iters=100; }
    for stack in 500 2000 8000; do
      for side in $sides; do
        only=gpu; sub=0; [ "$side" = cpu ] && only=cpu; [ "$side" = subtree ] && sub=1
        env ONLY=$only GPU_SUBTREE=$sub BOARD=$board STACK=$stack "$BIN" $spot $iters plain f32 2>/dev/null | sed "s/^/$side rep $r stack $stack | /" >> "$OUT/iterations.txt"
      done
    done
  done
done
# Whole solves to 0.3 % of the pot, the three in turn; repeat 0 compiles the shaders and does not count.
for spec in "flop Kh7d2c 2000" "flop 9h8h5d 500" "flop Ah9h5h 2000" "flop KsKd5h 8000" "turn Kh7d2c5s 2000" "turn Ah9h5h2h 8000" "turn 9h8h5d2c 500"; do
  read -r spot board stack <<< "$spec"
  env TARGET=0.3 REPS="$REPS" BOARD="$board" STACK="$stack" "$BIN" "$spot" 1 plain f32 >> "$OUT/solves.txt"
done
echo "saved in $OUT: $(wc -l < "$OUT/iterations.txt") iteration rows, $(wc -l < "$OUT/solves.txt") solves"
