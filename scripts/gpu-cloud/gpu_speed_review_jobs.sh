#!/usr/bin/env bash
# The review's runs of the GPU speed work (results/gpu_speed_2026-12-24, "Review"): gpu_speed_session.sh runs this instead of
# gpu_speed_jobs.sh with `runpod.sh launch --quick`. bash gpu_speed_review_jobs.sh OUTDIR
# Before (the mirror commit the pod fetched) and after (this tree), each figure a fresh process, the two alternating; the CUDA
# tests; long solves against the CPU (`gpu_accuracy`); device memory, enough and too little; the small river on Vulkan.
# No ante: dead money in the pot (1000 chips; river_polar 100).
set -uo pipefail
OUT=$1
THETA=$(cd "$(dirname "$0")/../.." && pwd)
FEATS=gpu-cubecl,gpu-cubecl-cuda
NEW=${CARGO_TARGET_DIR:-/root/theta-target}/release/examples
OLD=/root/base-target/release/examples
say() { echo "[review $(date -u +%H:%M:%S)] $*"; }

say "the code before, the accuracy program, the tests"
[ -d /opt/base ] || git -C "$THETA" worktree add -f /opt/base HEAD > /dev/null 2>&1
cp "$THETA"/crates/theta-postflop/examples/{cubecl_bench,gpu3_cubecl_bench}.rs /opt/base/crates/theta-postflop/examples/
(cd /opt/base && CARGO_TARGET_DIR=/root/base-target cargo build --release --locked -p theta-postflop --features $FEATS --example cubecl_bench --example gpu3_cubecl_bench) > /root/build_base.log 2>&1 &
(cd "$THETA" && cargo build --release --locked -p theta-postflop --features $FEATS --example cubecl_bench --example gpu_profile --example gpu3_cubecl_bench --example gpu_accuracy) > /root/build_bench.log 2>&1 &
(cd "$THETA" && CARGO_TARGET_DIR=/root/test-target cargo test --profile fast-test --locked -p theta-postflop --features $FEATS --lib --no-run) > /root/build_tests.log 2>&1 &
wait
tail -qn 1 /root/build_base.log /root/build_bench.log /root/build_tests.log

ab() { # SPOT ITERS PAYOFF STORAGE PATH REPS
  local r side bin
  for r in $(seq "$6"); do
    for side in $([ $((r % 2)) = 1 ] && echo old new || echo new old); do
      bin=$NEW; [ "$side" = old ] && bin=$OLD
      timeout 200 "$bin/cubecl_bench" "$1" "$2" "$3" "$4" "$5" 2>&1 | grep '^RESULT ' | sed "s/^RESULT {/{\"side\":\"$side\",\"rep\":$r,/" >> "$OUT/ab.jsonl"
    done
  done
}
cuda_tests() {
  local T; T=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' /root/build_tests.log)
  THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=cuda timeout 900 "$T" gpu_cubecl_cuda plan_bounds bounds:: tiers gpu3_ gpu_multiway gpu_fault gpu_lock gpu_unreached gpu_kernel df_acc realize::tests::gpu_flop --test-threads 1 --nocapture > "$OUT/tests_cuda.txt" 2>&1
  echo "tests exit $?" >> "$OUT/tests_cuda.txt"
  grep -E '^test .*(ok|FAILED|ignored)$|^test result|^tests exit' "$OUT/tests_cuda.txt" | tail -60
}
if [ "${REVIEW_PART:-1}" = 2 ]; then
  say "tests on CUDA"; cuda_tests
  # Flop types (dry and connected rainbow, two-tone, monotone, paired, trips) by chips behind (0.5, 2, 4, 8 pots): every flop
  # at 2 pots, three of them at every depth. The real menu (33 / 75 %, a raise). Before and after alternate.
  say "speed by flop and stack"
  grid() { # SPOT ITERS REPS BOARDS STACKS
    for b in $4; do for st in $5; do BOARD=$b STACK=$st ab "$1" "$2" plain f32 cc_cuda "$3"
      sed -i "s/^{\"side\"/{\"board\":\"$b\",\"stack\":$st,\"side\"/" "$OUT/ab.jsonl"; done; done
  }
  grid flop_real 4 2 "Kh7d2c 6c5d4h 9h8h5d Ah9h5h KsKd5h 7c7d7h" 2000
  grid flop_real 4 2 "Kh7d2c 9h8h5d Ah9h5h" "500 4000 8000"
  grid turn_big 30 2 "Kh7d2c5s 9h8h5d2c Ah9h5h2h KsKd5h2c" "500 2000 8000"
  mv "$OUT/ab.jsonl" "$OUT/ab_flops_stacks.jsonl"
  say "accuracy by flop and stack"
  export MENU=small ITERS=100,300
  for b in Kh7d2c 6c5d4h 9h8h5d Ah9h5h KsKd5h 7c7d7h; do for st in 500 2000 8000; do
    STACK=$st timeout 200 "$NEW/gpu_accuracy" "$b/f32/plain/iso" >> "$OUT/accuracy_flops_stacks.jsonl" 2>> "$OUT/accuracy_errors.txt"
  done; done
  unset MENU ITERS
  # Suit twins on trees solved in full (a full tree; exact bunching, which expands a reduced one): this kernel, then one hand a
  # thread on the old walk, whose bits are the kernel's before this work.
  say "suit twins on full trees"
  for b in KsKd5h2c Ah9h5h2h Kh9h5d2d; do for c in f32/plain/full f32/bunch/iso; do
    CPU=0 "$NEW/gpu_accuracy" "$b/$c" >> "$OUT/twins_new.jsonl" 2>> "$OUT/accuracy_errors.txt"
    CPU=0 THETA_CUBECL_FLAT=0 THETA_CUBECL_TG=1024 "$NEW/gpu_accuracy" "$b/$c" >> "$OUT/twins_old_walk.jsonl" 2>> "$OUT/accuracy_errors.txt"
  done; done
  # A game too big for what is free, then a small one in the same process: a clear error, then a normal solve.
  say "too little memory"
  gcc -O1 -o /root/gpu_fill "$THETA/scripts/gpu-cloud/gpu_fill.c" -ldl
  /root/gpu_fill 1200 > "$OUT/memory_short.txt" 2>&1 & F=$!
  sleep 4
  CPU=0 ITERS=20 timeout 200 "$NEW/gpu_accuracy" Kh7d2c/f32/plain/full Kh7d2c5s9h/f32/plain/full >> "$OUT/memory_short.txt" 2>&1
  kill $F
  cut -c1-600 "$OUT/memory_short.txt"
  exit 0
fi
say "before / after, CUDA"
for s in "river_polar 8000" "river 6000" "river_big 4000" "river_wide 3000" "turn 800" "turn_big 100" "flop 60"; do ab $s plain f32 cc_cuda 5; done
ab flop_real 8 plain f32 cc_cuda 3
for st in li 16 compact; do for s in "turn 400" "turn_big 40"; do ab $s plain $st cc_cuda 2; done; done
for r in 1 2 3; do
  for side in $([ $((r % 2)) = 1 ] && echo old new || echo new old); do
    bin=$NEW; [ "$side" = old ] && bin=$OLD
    for s in "river 400" "river_big 200" "turn_mid 100" "turn 60" "flop 5"; do
      set -- $s
      [ "$r" = 3 ] && [ "$1" = flop ] && continue
      CPU=0 timeout 200 "$bin/gpu3_cubecl_bench" "$1" "$2" 1 > "$OUT/3way_$1_${side}_$r.txt" 2>&1
    done
  done
done

say "tests on CUDA"
cuda_tests

say "accuracy: turns"
acc() { timeout "$1" "$NEW/gpu_accuracy" "${@:3}" >> "$OUT/$2" 2>> "$OUT/accuracy_errors.txt"; }
for b in KsKd5h2c Ah9h5h2h Kh9h5d2d Kh7d2c5s; do
  for st in f32 li compact 16; do for t in iso full; do acc 120 accuracy.jsonl "$b/$st/plain/$t"; done; done
  for p in lock rake icm bunch; do acc 120 accuracy.jsonl "$b/f32/$p/iso"; done
  for p in lock rake icm; do acc 120 accuracy.jsonl "$b/li/$p/iso"; done
done
say "accuracy: flops"
export MENU=small ITERS=100,300
for b in KsKd5h Ah9h5h Kh9h5d Kh7d2c; do acc 200 accuracy_flops.jsonl "$b/f32/plain/iso"; acc 200 accuracy_flops.jsonl "$b/li/plain/iso"; done
unset MENU ITERS

say "device memory"
mem() { # LABEL COMMAND...: the most device memory in use while it runs, MB
  local label=$1 most=0 x; shift
  "$@" > /root/mem_run.txt 2>&1 & local pid=$!
  while kill -0 $pid 2>/dev/null; do x=$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -1); [ "$x" -gt "$most" ] && most=$x; done
  wait $pid; echo "$label: exit $?, at most $most MB in use; $(tail -c 700 /root/mem_run.txt | tr '\n' ' ')" >> "$OUT/memory.txt"
}
echo "idle: $(nvidia-smi --query-gpu=memory.used --format=csv,noheader)" > "$OUT/memory.txt"
for s in "river 3000" "turn 400" "turn_big 40" "flop 20" "flop_real 6"; do
  set -- $s
  mem "$1 before" timeout 200 "$OLD/cubecl_bench" "$1" "$2" plain f32 cc_cuda
  mem "$1 after" timeout 200 "$NEW/cubecl_bench" "$1" "$2" plain f32 cc_cuda
done
gcc -O1 -o /root/gpu_fill "$THETA/scripts/gpu-cloud/gpu_fill.c" -ldl
for left in 3000 1200 700; do
  /root/gpu_fill $left > /root/fill.txt 2>&1 & F=$!
  sleep 4; cat /root/fill.txt >> "$OUT/memory.txt"
  mem "flop_real solve, $left MB free" timeout 100 "$NEW/cubecl_bench" flop_real 4 plain f32 cc_cuda
  kill $F; wait $F 2>/dev/null; sleep 1
done
cat "$OUT/memory.txt"

say "the small river on Vulkan"
apt-get install -y -qq --no-install-recommends vulkan-tools mesa-vulkan-drivers pciutils > /dev/null 2>&1
if timeout 300 bash "$THETA/scripts/gpu-cloud/nvidia_vulkan.sh" "$OUT" > "$OUT/vulkan_setup.txt" 2>&1; then
  export WGPU_BACKEND=vulkan THETA_GPU_ADAPTER=nvidia
  ab river 6000 plain f32 cc_min 12
else
  echo "no NVIDIA Vulkan device"
fi
