#!/usr/bin/env bash
# CubeCL on Vulkan: its SPIR-V compiler against WGSL on a rented NVIDIA GPU (results/no_wgsl_2026-12-24), run INSIDE the
# container like bench_cubecl.sh (same wrapper: hard time limit, results as a base64 tarball between markers, idle, exit):
#   scripts/gpu-cloud/runpod.sh run --code --script scripts/gpu-cloud/vulkan_spirv.sh --gpu "NVIDIA GeForce RTX 4090" --cloud community --minutes 40 --yes
# THETA_BENCH_SKIP_MAIN=1: the suites only. The suites' program has CUDA too, for the bounds measurement and CUDA's own bounds and bunching tests.
#
# The CubeCL suites (SPIR-V) against the CPU, then examples/vulkan_ab.rs: both compilers in one process, alternating.
# No ante: every spot is postflop, the pot is dead money at the root.
set -uo pipefail

MINUTES=${THETA_BENCH_MINUTES:-40}
IDLE=${THETA_IDLE_MINUTES:-3}
[ "$IDLE" -gt 3 ] && IDLE=3   # the launcher follows the log: no need to pay for ten idle minutes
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
  say "theta SPIR-V against WGSL: hard limit ${MINUTES} min for the work, then ${IDLE} min idle"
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
OUT="$THETA/results/gpu_cloud_$(date -u +%Y-%m-%d)_${SLUG}_vulkan_spirv"
mkdir -p "$OUT/raw"
echo "$OUT" > "$STATE/outdir"
say "GPU: $GPU_NAME -> $OUT"

# Rust and the build start now, beside the driver's download.
(command -v cargo >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
 . "$HOME/.cargo/env"
 cd "$THETA" && export CARGO_TARGET_DIR=/root/theta-target
 cargo test --profile fast-test --locked -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --lib --no-run
 [ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] || cargo build --release --locked -p theta-postflop --features gpu-cubecl --example vulkan_ab
 touch /root/built) > "$OUT/raw/build.txt" 2>&1 &
BUILD=$!

say "NVIDIA Vulkan (nvidia_vulkan.sh)"
timeout 420 bash "$HERE/nvidia_vulkan.sh" "$OUT/raw" || { say "no NVIDIA Vulkan device: nothing to measure"; kill $BUILD; touch "$STATE/failed"; exit 1; }
export THETA_GPU_ADAPTER=${THETA_GPU_ADAPTER:-nvidia}
{
  echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "theta_commit: $(git -C "$THETA" rev-parse HEAD 2>/dev/null || echo unknown) + patch, launched from ${THETA_LAUNCHED_FROM:-unknown}"
  echo "gpu: $GPU_NAME"
  echo "driver: $(nvidia-smi --query-gpu=driver_version --format=csv,noheader | head -1)"
  echo "cpus: $(nproc)"
  echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
} > "$OUT/machine.txt"
vulkaninfo --summary > "$OUT/raw/vulkaninfo.txt" 2>&1 || true

set +e
say "build"
wait $BUILD
tail -4 "$OUT/raw/build.txt"
. "$HOME/.cargo/env"; rustc --version >> "$OUT/machine.txt"
export CARGO_TARGET_DIR=/root/theta-target THETA_GPU_TEST=1 THETA_COMPAT=hrc
# The path cargo printed: cargo 1.100 no longer puts test programs in deps/.
T=$(sed -n 's/^ *Executable unittests src\/lib.rs (\(.*\))$/\1/p' "$OUT/raw/build.txt" | tail -1)
[ -x "$T" ] || say "no test program: the suites cannot run"
cd "$THETA/crates/theta-postflop"

say "the solver's own device"
THETA_CUBECL_RUNTIME=wgpu timeout 120 "$T" routes_to_the_cubecl_kernel --nocapture --test-threads 1 > "$OUT/raw/tests_router.txt" 2>&1; echo "tests_router_exit: $?" >> "$OUT/machine.txt"
tail -5 "$OUT/raw/tests_router.txt"
[ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] || say "speed and exactness: SPIR-V against WGSL"
[ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] || timeout 900 "$CARGO_TARGET_DIR/release/examples/vulkan_ab" > "$OUT/raw/vulkan_ab.jsonl" 2> "$OUT/raw/vulkan_ab.stderr.txt" || echo "vulkan_ab failed: $?" >> "$OUT/machine.txt"
say "a write past a buffer, on every runtime here"
timeout 120 "$T" which_checked gpu_cubecl_cuda_broken --include-ignored --nocapture --test-threads 1 > "$OUT/raw/tests_bounds.txt" 2>&1; echo "tests_bounds_exit: $?" >> "$OUT/machine.txt"
grep BOUNDS "$OUT/raw/tests_bounds.txt"
say "the CubeCL suites against the CPU (SPIR-V)"
THETA_CUBECL_RUNTIME=wgpu timeout 900 "$T" gpu_cubecl_wgpu vulkan_never gpu_check gpu_unreached gpu_lock_tests gpu_fault_tests --include-ignored --nocapture --test-threads 1 > "$OUT/raw/tests_vulkan.txt" 2>&1; echo "tests_vulkan_exit: $?" >> "$OUT/machine.txt"
say "3-way"
THETA_CUBECL_RUNTIME=wgpu timeout 300 "$T" gpu_df gpu3_ --nocapture --test-threads 1 > "$OUT/raw/tests_3way.txt" 2>&1; echo "tests_3way_exit: $?" >> "$OUT/machine.txt"
grep -hE 'BOUNDS|test result|FAILED|refused|panicked' "$OUT"/raw/tests_*.txt | cut -c1-300 > "$OUT/summary.txt"
cat "$OUT/machine.txt" >> "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"
echo "minutes: $(( ($(date +%s) - START) / 60 ))" >> "$OUT/machine.txt"
