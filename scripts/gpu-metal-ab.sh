#!/usr/bin/env bash
# The native Metal versions of the GPU speed work (results/gpu_speed_2026-12-24): agreement tests, then old against new.
#
#   scripts/gpu-metal-ab.sh [OUTDIR] [REPS]     (default results/gpu_speed_2026-12-24/raw/mac, 3 rotated runs a side)
#
# On an Apple silicon Mac, quiet, about 25 minutes (an estimate). Both new paths are on by default since 2026-12-24 (results/gpu_speed_2026-12-24/METAL.md);
# the "old" side turns them off:
#   THETA_METAL_TIERS=0   2-way: the old cut, without small units and tiers of upper walks (gpu_subtree.rs, `SubtreeSolver::build`)
#   THETA_GPU3_FUSE=0     3-way: a pass's terminals depth by depth (gpu_multiway_plan.rs, `build`)
# A failed test or bench run ends the script with a non-zero status. To go back for good: the default in those two functions.
# Timings only count if every test passed.
set -euo pipefail
[ "$(uname -s)" = Darwin ] || { echo "gpu-metal-ab.sh: needs a Mac (Metal)" >&2; exit 2; }
cd "$(dirname "$0")/.."
OUT=${1:-results/gpu_speed_2026-12-24/raw/mac}
REPS=${2:-3}
CORES=${CORES:-$(system_profiler SPDisplaysDataType | awk '/Total Number of Cores/ && !n {n = $NF} END {print n}')}
CORES=${CORES:-14}
mkdir -p "$OUT"
{ sysctl -n machdep.cpu.brand_string; sw_vers; echo "GPU cores: $CORES"; git rev-parse HEAD; date -u; } > "$OUT/machine.txt"

# No WGSL route on Macs (owner, 2026-12-24): native Metal and CubeCL on Metal only.
NO_WGSL=(--skip wgsl --skip gpu_cubecl_auto_matches_the_cpu_kernel)
T=(cargo test --profile fast-test --locked -p theta-postflop --features "gpu,gpu-cubecl,gpu-cubecl-metal" --lib)
"${T[@]}" -- gpu subtree tiers --nocapture --test-threads 1 "${NO_WGSL[@]}" 2>&1 | tee "$OUT/tests.txt"
THETA_METAL_TIERS=0 "${T[@]}" -- gpu subtree --nocapture --test-threads 1 "${NO_WGSL[@]}" 2>&1 | tee "$OUT/tests_tiers_off.txt"
THETA_GPU3_FUSE=0 "${T[@]}" -- gpu3_ --nocapture --test-threads 1 "${NO_WGSL[@]}" 2>&1 | tee "$OUT/tests_fuse_off.txt"

cargo build --release --locked -p theta-postflop --features gpu --example gpu_bench --example gpu3_bench
BIN=${CARGO_TARGET_DIR:-target}/release/examples
for r in $(seq "$REPS"); do
  sides="old new"; [ $((r % 2)) = 0 ] && sides="new old"
  for side in $sides; do
    tiers=0; fuse=0
    [ "$side" = new ] && { tiers=$CORES; fuse=1; }
    # Spot, iterations, storage, board, chips behind (the pot is 1000): dry and connected rainbow, two-tone, monotone, paired;
    # half a pot to 8 pots behind.
    for spec in "river 1000 f32 Kh7d2c5s9h 2000" "turn 200 f32 Kh7d2c5s 2000" "turn 200 li Kh7d2c5s 2000" "turn 200 16 Kh7d2c5s 2000" \
      "turn 200 f32 9h8h5d2c 500" "turn 200 f32 Ah9h5h2h 8000" "turn 200 f32 KsKd5h2c 4000" \
      "flop 10 f32 Kh7d2c 3500" "flop 10 16 Kh7d2c 3500" "flop 10 f32 9h8h5d 500" "flop 10 f32 Ah9h5h 2000" "flop 10 f32 KsKd5h 8000" "flop 10 f32 6c5d4h 2000"; do
      read -r spot iters storage board stack <<< "$spec"
      env ONLY=gpu GPU_SUBTREE=1 BOARD="$board" STACK="$stack" THETA_METAL_TIERS=$tiers "$BIN/gpu_bench" "$spot" "$iters" plain "$storage" > "$OUT/2way_${spot}_${storage}_${board}_${stack}_${side}_$r.txt" 2>&1
    done
    for spec in "river 200" "turn 30"; do
      read -r spot iters <<< "$spec"
      env CPU=0 THETA_GPU3_FUSE=$fuse "$BIN/gpu3_bench" "$spot" "$iters" > "$OUT/3way_${spot}_${side}_$r.txt" 2>&1
    done
  done
done
grep -hE "per iteration|ms/iter" /dev/null "$OUT"/[23]way_*.txt || true
echo "saved in $OUT"
