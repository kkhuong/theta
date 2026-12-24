#!/usr/bin/env bash
# The final runs of the GPU speed work (gpu_speed_session.sh; results/gpu_speed_2026-12-24): bash gpu_speed_jobs.sh OUTDIR
# Before (the mirror commit the pod fetched, untouched kernels) and after (this tree) built side by side, each figure a
# fresh process, the two rotated every repeat, on CUDA and on Vulkan; then the CUDA tests, whole solves, the rounding trace.
# (The profile's runs are this file at f0c4e950, the first changes' at c96c0292.) THETA_BENCH_SKIP_MAIN=1: a second card, the
# before / after on CUDA only, fewer runs.
set -uo pipefail
THETA_SPEED_SHORT=${THETA_BENCH_SKIP_MAIN:-0}
OUT=$1
THETA=$(cd "$(dirname "$0")/../.." && pwd)
FEATS=gpu-cubecl,gpu-cubecl-cuda
NEW=${CARGO_TARGET_DIR:-/root/theta-target}/release/examples
OLD=/root/base-target/release/examples
say() { echo "[jobs $(date -u +%H:%M:%S)] $*"; }

say "the code before, and the tests"
[ -d /opt/base ] || git -C "$THETA" worktree add -f /opt/base HEAD > /dev/null 2>&1
# The same bench on both sides: only the kernels differ.
cp "$THETA"/crates/theta-postflop/examples/{cubecl_bench,gpu3_cubecl_bench}.rs /opt/base/crates/theta-postflop/examples/
(cd /opt/base && CARGO_TARGET_DIR=/root/base-target cargo build --release --locked -p theta-postflop --features $FEATS --example cubecl_bench --example gpu3_cubecl_bench) > /root/build_base.log 2>&1 &
(cd "$THETA" && cargo build --release --locked -p theta-postflop --features $FEATS --example cubecl_bench --example gpu_profile --example gpu3_cubecl_bench) > /root/build_bench.log 2>&1 &
[ "${THETA_SPEED_SHORT:-0}" = 1 ] || { (cd "$THETA" && CARGO_TARGET_DIR=/root/test-target cargo test --profile fast-test --locked -p theta-postflop --features $FEATS --lib --no-run) > /root/build_tests.log 2>&1 & }
wait
tail -qn 1 /root/build_base.log /root/build_bench.log /root/build_tests.log 2>/dev/null

ab() { # SPOT ITERS PAYOFF STORAGE PATH REPS
  local r side bin
  for r in $(seq "$6"); do
    for side in $([ $((r % 2)) = 1 ] && echo old new || echo new old); do
      bin=$NEW; [ "$side" = old ] && bin=$OLD
      timeout 200 "$bin/cubecl_bench" "$1" "$2" "$3" "$4" "$5" 2>&1 | grep '^RESULT ' | sed "s/^RESULT {/{\"side\":\"$side\",\"rep\":$r,/" >> "$OUT/ab.jsonl"
    done
  done
}
say "before / after, CUDA"
for s in "river_polar 4000" "river 3000" "river_big 2000" "river_wide 1500" "turn 400" "turn_big 60" "flop 40"; do ab $s plain f32 cc_cuda 5; done
ab flop_real 6 plain f32 cc_cuda 2
[ "$THETA_SPEED_SHORT" = 1 ] && ab turn_big 40 plain 16 cc_cuda 2
[ "$THETA_SPEED_SHORT" = 1 ] || for st in li 16 compact; do for s in "river 2000" "turn 300" "turn_big 40"; do ab $s plain $st cc_cuda 3; done; done
[ "$THETA_SPEED_SHORT" = 1 ] || for s in "river 600" "turn 60"; do ab $s exact f32 cc_cuda 3; done
[ "$THETA_SPEED_SHORT" = 1 ] || ab turn 300 icm f32 cc_cuda 3
for r in 1 2 3; do
  for side in $([ $((r % 2)) = 1 ] && echo old new || echo new old); do
    bin=$NEW; [ "$side" = old ] && bin=$OLD
    for s in "river 400" "river_big 100" "turn_mid 100" "turn 60" "flop 5" "label 5"; do
      set -- $s
      [ "$r" = 3 ] && { [ "$1" = flop ] || [ "$1" = label ]; } && continue
      CPU=0 timeout 200 "$bin/gpu3_cubecl_bench" "$1" "$2" 1 > "$OUT/3way_$1_${side}_$r.txt" 2>&1
    done
  done
done
say "CPU"
for s in river river_big turn turn_big flop; do timeout 100 "$NEW/gpu_profile" "$s" cpu >> "$OUT/cpu.txt" 2>&1; done
[ "${THETA_SPEED_SHORT:-0}" = 1 ] && exit 0

say "tests on CUDA"
T=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' /root/build_tests.log)
THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=cuda timeout 900 "$T" gpu_cubecl_cuda gpu3_ gpu_multiway gpu_fault gpu_lock gpu_unreached gpu_kernel df_acc realize::tests::gpu_flop --test-threads 1 --nocapture > "$OUT/tests_cuda.txt" 2>&1
echo "tests exit $?" >> "$OUT/tests_cuda.txt"
grep -E '^test .*(ok|FAILED|ignored)$|^test result|^tests exit' "$OUT/tests_cuda.txt" | tail -60

say "whole solves, rounding"
for s in river_big turn turn_big flop; do SOLVES=3 REPS=3 timeout 120 "$NEW/gpu_profile" "$s" setup solve > "$OUT/solve_$s.txt" 2>&1; done
SOLVES=1 REPS=1 timeout 200 "$NEW/gpu_profile" flop_real setup solve > "$OUT/solve_flop_real.txt" 2>&1
NUDGE=23 timeout 240 "$NEW/gpu_profile" turn_big trace > "$OUT/trace_turn_big.txt" 2>&1
NUDGE=23 THETA_CUBECL_TG=1024 THETA_CUBECL_FLAT=0 timeout 240 "$NEW/gpu_profile" turn_big trace > "$OUT/trace_turn_big_tg1024.txt" 2>&1
NUDGE=3 MAXIT=100 timeout 200 "$NEW/gpu_profile" flop trace > "$OUT/trace_flop.txt" 2>&1

say "before / after, Vulkan"
apt-get install -y -qq --no-install-recommends vulkan-tools mesa-vulkan-drivers pciutils > /dev/null 2>&1
if timeout 300 bash "$THETA/scripts/gpu-cloud/nvidia_vulkan.sh" "$OUT" > "$OUT/vulkan_setup.txt" 2>&1; then
  export WGPU_BACKEND=vulkan THETA_GPU_ADAPTER=nvidia
  for s in "river 1500" "river_big 800" "turn 100" "turn_big 10" "flop 6"; do ab $s plain f32 cc_min 3; done
else
  echo "no NVIDIA Vulkan device"
fi
