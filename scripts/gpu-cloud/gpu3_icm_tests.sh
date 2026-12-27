#!/usr/bin/env bash
# 3-way ICM, bounties and FGS on a rented NVIDIA GPU (results/3way_icm_gpu_2026-12-24), run INSIDE the container like
# gpu_twins_tests.sh (same wrapper: hard time limit, results as a base64 tarball between =====THETA-RESULTS-BEGIN/END=====,
# idle, exit): the 3-way CubeCL tests on CUDA in double-float (chip EV and the pair kernel's: terminals, planted faults,
# steps, solves, suit twins), the operation's test under theta-preflop's own valuations (theta-api), the pair tests on Vulkan
# (refused where double-float breaks: the log says so; then in compensated f32), and the bench: chip EV against the
# engine before this work (same state hash, same speed), then ICM, bounties and tournament ICM against the CPU.
# --quick (THETA_BENCH_QUICK=1): the CUDA and operation tests only. No ante anywhere: the spots are postflop with dead money in the pot. Payouts: gpu_multiway_pays.rs, examples/gpu3_common.
set -uo pipefail

MINUTES=${THETA_BENCH_MINUTES:-50}
IDLE=${THETA_IDLE_MINUTES:-10}
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench
[ -d /workspace ] && [ -w /workspace ] && STATE=/workspace/theta-bench
mkdir -p "$STATE"

say() { echo "[bench $(date -u +%H:%M:%S)] $*"; }

print_results() { # tgz
  local tgz=$1 sum
  sum=$(sha256sum "$tgz" | cut -d' ' -f1)
  echo
  [ -f "$STATE/summary.txt" ] && cat "$STATE/summary.txt"
  echo
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$sum====="
  base64 -w 0 "$tgz" | fold -w 1000
  echo
  echo "=====THETA-RESULTS-END====="
  echo
}

idle_then_exit() {
  [ -f "$STATE/failed" ] && [ "$IDLE" -gt 2 ] && IDLE=2
  say "done; waiting ${IDLE} min for the logs to be read, then exiting"
  sleep "$((IDLE * 60))"
  exit 0
}

if [ "${1:-}" != --inner ] && [ -f "$STATE/done" ]; then
  say "results already made in this pod; printing them again"
  print_results "$(cat "$STATE/done")"
  idle_then_exit
fi

if [ "${1:-}" != --inner ]; then
  say "theta 3-way tournament payoffs: hard limit ${MINUTES} min for the work, then ${IDLE} min idle"
  timeout --kill-after=30 "$((MINUTES * 60))" bash "$0" --inner
  rc=$?
  [ $rc -ne 0 ] && say "benchmark ended with status $rc (124: time limit); packing what finished"
  out=$(cat "$STATE/outdir" 2>/dev/null)
  if [ -n "$out" ] && [ -d "$out" ]; then
    echo "exit status $rc (124: time limit)" > "$out/exit_status.txt"
    tgz="$STATE/$(basename "$out").tgz"
    tar -C "$(dirname "$out")" -czf "$tgz" "$(basename "$out")"
    echo "$tgz" > "$STATE/done"
    print_results "$tgz"
  else
    say "no results folder was made (setup failed early; the log above says why)"
  fi
  idle_then_exit
fi

set -e
export DEBIAN_FRONTEND=noninteractive
export WGPU_BACKEND=${WGPU_BACKEND:-vulkan}
export CARGO_TERM_COLOR=never
START=$(date +%s)

say "packages"
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils \
  libvulkan1 vulkan-tools mesa-vulkan-drivers pciutils zlib1g-dev libzstd-dev libxml2-dev >/dev/null

GPU_NAME=$(nvidia-smi --query-gpu=name --format=csv,noheader 2>/dev/null | head -1 || true)
[ -n "$GPU_NAME" ] || GPU_NAME=unknown
SLUG=$(echo "$GPU_NAME" | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g; s/^_//; s/_$//' | cut -c1-40)
OUT="$THETA/results/gpu_cloud_$(date -u +%Y-%m-%d)_${SLUG}_3way_icm"
mkdir -p "$OUT/raw"
echo "$OUT" > "$STATE/outdir"
say "GPU: $GPU_NAME -> $OUT"

say "NVIDIA Vulkan (nvidia_vulkan.sh)"
if timeout 420 bash "$HERE/nvidia_vulkan.sh" "$OUT/raw"; then :; else
  say "no NVIDIA Vulkan device: the Vulkan paths will fail; CUDA still runs"
fi
export THETA_GPU_ADAPTER=${THETA_GPU_ADAPTER:-nvidia}
{
  echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "theta_commit: $(git -C "$THETA" rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "gpu: $GPU_NAME"
  echo "runpod_pod_id: ${RUNPOD_POD_ID:-n/a}"
  echo "cpus: $(nproc)"
  echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
} > "$OUT/machine.txt"
(nvidia-smi 2>&1 || echo "no nvidia-smi") > "$OUT/raw/nvidia-smi.txt"
(vulkaninfo --summary 2>&1 || echo "vulkaninfo failed") > "$OUT/raw/vulkaninfo.txt"
grep -E 'deviceName|driverInfo' "$OUT/raw/vulkaninfo.txt" | sed 's/^/  vulkan: /' || true

say "Rust"
if ! command -v cargo >/dev/null; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 >/dev/null 2>&1
fi
. "$HOME/.cargo/env"
rustc --version | tee -a "$OUT/machine.txt"
cd "$THETA"
export CARGO_TARGET_DIR=/root/theta-target
# No gpu-cubecl-spirv: its Vulkan device request (every adapter feature, through ash) fails on Runpod's partly mounted
# NVIDIA driver; cc_min (a device Theta requests, WGSL) is the CubeCL Vulkan path here.
FEATS=gpu-cubecl,gpu-cubecl-cuda

say "build the tests and the bench (--features $FEATS)"
t0=$(date +%s)
cargo test --profile fast-test --locked -p theta-postflop --features "$FEATS" --lib --example gpu3_cubecl_bench --no-run 2>&1 | tail -3
echo "build_seconds_tests: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"

set +e
: > "$OUT/summary.txt"
note() { echo "$*" | tee -a "$OUT/summary.txt"; cp "$OUT/summary.txt" "$STATE/summary.txt"; }
run_tests() { # name, env, filters: the outcome, the measured gaps and every failure into the summary
  local name=$1 envs=$2; shift 2
  env THETA_GPU_TEST=1 $envs cargo test --profile fast-test --locked -p theta-postflop --features "$FEATS" --lib -- \
    "$@" --nocapture --test-threads 1 > "$OUT/raw/tests_$name.txt" 2>&1
  note "== tests $name: exit $?"
  grep -E '^test |test result|gpu3-vs|contract|worst|planted|step|twins|skipped|refused|panicked' "$OUT/raw/tests_$name.txt" | cut -c1-260 | tee -a "$OUT/summary.txt"
}
run_tests cuda THETA_CUBECL_RUNTIME=cuda gpu_multiway

if [ "${THETA_BENCH_QUICK:-0}" != 1 ]; then
say "bench: the base commit and this one"
bin=$CARGO_TARGET_DIR/release/examples
cargo build --release --locked -p theta-postflop --features "$FEATS" --example gpu3_cubecl_bench 2>&1 | tail -1
cp "$bin/gpu3_cubecl_bench" /root/bench_new
note "nproc $(nproc); the CPU timings use every one of them"
for pays in icm pko mtt; do
  for c in "river 200 100" "river_big 100 50" "turn_mid 40 6" "turn 20 3" "flop 6 2" "label 4 1"; do
    note "== bench PAYS=$pays $c"
    PAYS=$pays PROFILE=1 CPU1=0 timeout 300 /root/bench_new $c 2>&1 | tee "$OUT/raw/bench_${pays}_${c%% *}.txt" | grep -E 'class|per iteration|profile|check|MB of' | tee -a "$OUT/summary.txt"
  done
done
for c in river turn; do
  note "== whole solves PAYS=icm $c"
  PAYS=icm SOLVE=300 timeout 400 /root/bench_new $c 2>&1 | tee "$OUT/raw/solve_icm_$c.txt" | grep solve | tee -a "$OUT/summary.txt"
done
# The base: the pod fetched one public commit and patched it (runpod.sh --code), so its HEAD is the engine before this
# work, as long as nothing else on the way to it touched the 3-way files. This commit's bench on it (no `pairs` time there).
base=/root/theta-base
if ! git -C "$THETA" diff --quiet HEAD -- crates/theta-postflop/src/gpu_multiway.metal; then
  git -C "$THETA" worktree add -q --detach "$base" HEAD &&
    cp -r "$THETA"/crates/theta-postflop/examples/gpu3_* "$base/crates/theta-postflop/examples/" &&
    sed -i 's/pr\.pairs/0.0/g' "$base"/crates/theta-postflop/examples/gpu3_*.rs && cd "$base" &&
    CARGO_TARGET_DIR=/root/target-base cargo build --release --locked -p theta-postflop --features "$FEATS" --example gpu3_cubecl_bench 2>&1 | tail -1
  cd "$THETA"
fi
if [ -x /root/target-base/release/examples/gpu3_cubecl_bench ]; then
  for c in "river 400" "turn_mid 60" "turn 30" "label 6"; do
    for round in 1 2 3; do
      for who in base new; do
        b=/root/bench_new; [ $who = base ] && b=/root/target-base/release/examples/gpu3_cubecl_bench
        note "chip EV $c $who $round: $(HASH=1 CPU=0 timeout 300 $b $c 2>&1 | tee -a "$OUT/raw/chip_ev_$who.txt" | grep -E 'per iteration|hash' | tr '\n' ' ')"
      done
    done
  done
fi

fi

say "theta-api: the operation under theta-preflop's valuations"
THETA_GPU_TEST=1 cargo test --profile fast-test --locked -p theta-api --features "$FEATS" --test gpu_multiway_payoffs -- --nocapture --test-threads 1 > "$OUT/raw/tests_api.txt" 2>&1
note "== tests api: exit $?"
grep -E '^test |test result|step|EVs as|auto, |no GPU|panicked' "$OUT/raw/tests_api.txt" | cut -c1-260 | tee -a "$OUT/summary.txt"
[ "${THETA_BENCH_QUICK:-0}" = 1 ] || run_tests vulkan THETA_CUBECL_RUNTIME=wgpu gpu_multiway_cubecl::pairs
[ "${THETA_BENCH_QUICK:-0}" = 1 ] || run_tests vulkan_f32 "THETA_CUBECL_RUNTIME=wgpu THETA_GPU3_DF=0" pairs_terminals pairs_planted pairs_steps
set -e
say "finished in $(( ($(date +%s) - START) / 60 )) min"
