#!/usr/bin/env bash
# The GPU twin tests on a rented NVIDIA GPU (results/gpu_twins_2026-12-23), run INSIDE the container like bench_cubecl.sh
# (same wrapper: hard time limit, results as a base64 tarball between =====THETA-RESULTS-BEGIN/END=====, idle, exit):
# the CubeCL tests against the CPU on CubeCL's CUDA runtime and on Vulkan (wgpu): the 2-player zero-reach test
# (gpu_unreached_tests), the 3-way CubeCL tests (gpu_multiway_cubecl, zero-reach among them) and the dead-card river tests
# (gpu_dead_rivers_tests, present when the checkout has branch theta-dead-rivers-gpu merged). THETA_GPU_TEST=1: a missing
# device or a skipped 3-way solve is not a pass (the log says skipped). THETA_TWINS_FILTERS: test name filters.
# No ante anywhere: the tests' spots are postflop with dead money in the pot.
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
  say "theta CubeCL benchmark: hard limit ${MINUTES} min for the work, then ${IDLE} min idle"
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
OUT="$THETA/results/gpu_twins_cloud_$(date -u +%Y-%m-%d)_$SLUG"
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

FILTERS=${THETA_TWINS_FILTERS:-"gpu_unreached_tests gpu_multiway_cubecl gpu_dead_rivers_tests"}

say "build the lib tests (--features $FEATS)"
t0=$(date +%s)
cargo test --profile fast-test --locked -p theta-postflop --features "$FEATS" --lib --no-run 2>&1 | tail -3
echo "build_seconds_tests: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"

# One run per runtime; a failure of one does not stop the other. The gap lines (`gpu-vs-cpu ...`) are the numbers.
set +e
: > "$OUT/tests_summary.txt"
for rt in cuda wgpu; do
  say "tests on the CubeCL $rt runtime"
  THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=$rt cargo test --profile fast-test --locked -p theta-postflop --features "$FEATS" --lib -- \
    $FILTERS --nocapture --test-threads 1 > "$OUT/raw/tests_$rt.txt" 2>&1
  rc=$?
  echo "tests_exit_$rt: $rc" >> "$OUT/machine.txt"
  { echo "== runtime $rt: exit $rc"; grep -E '^test |test result|gpu-vs-cpu|skipped|panicked' "$OUT/raw/tests_$rt.txt"; } | tee -a "$OUT/tests_summary.txt"
done
set -e
cp "$OUT/tests_summary.txt" "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"
say "finished in $(( ($(date +%s) - START) / 60 )) min"
