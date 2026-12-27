#!/usr/bin/env bash
# The independent reference solver's checks (results/reference_solver_2026-12-23) on a rented NVIDIA GPU: the CubeCL kernels
# (2 players and 3 players) judged by the reference's best response. Runs INSIDE the pod, started by
#   scripts/gpu-cloud/runpod.sh run --script scripts/gpu-cloud/reference_cubecl.sh --gpu "NVIDIA L4" --minutes 40 --code --yes
# Same wrapper as bench_cubecl.sh (hard time limit, results printed as a base64 tarball, idle, exit). Builds the tests with
# `gpu-cubecl,gpu-cubecl-cuda,reference` in release mode and runs `reference::gpu_tests` (THETA_GPU_TEST=1), then the whole
# `reference::` set once on the pod's CPU (the CI-sized checks, as a timing and a second machine).
set -uo pipefail

MINUTES=${THETA_BENCH_MINUTES:-40}
IDLE=${THETA_IDLE_MINUTES:-2}
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench
[ -d /workspace ] && [ -w /workspace ] && STATE=/workspace/theta-bench
mkdir -p "$STATE"
say() { echo "[reference $(date -u +%H:%M:%S)] $*"; }

print_results() {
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
  print_results "$(cat "$STATE/done")"
  idle_then_exit
fi

if [ "${1:-}" != --inner ]; then
  say "reference-solver checks on a rented GPU: hard limit ${MINUTES} min, then ${IDLE} min idle"
  timeout --kill-after=30 "$((MINUTES * 60))" bash "$0" --inner
  rc=$?
  out=$(cat "$STATE/outdir" 2>/dev/null)
  if [ -n "$out" ] && [ -d "$out" ]; then
    echo "exit status $rc (124: time limit)" > "$out/exit_status.txt"
    tgz="$STATE/$(basename "$out").tgz"
    tar -C "$(dirname "$out")" -czf "$tgz" "$(basename "$out")"
    echo "$tgz" > "$STATE/done"
    print_results "$tgz"
  else
    say "no results folder was made (setup failed early; the log above says why)"
    touch "$STATE/failed"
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
OUT="$THETA/results/reference_solver_cloud_$(date -u +%Y-%m-%d)_$SLUG"
mkdir -p "$OUT/raw"
echo "$OUT" > "$STATE/outdir"
say "GPU: $GPU_NAME -> $OUT"

say "NVIDIA Vulkan (nvidia_vulkan.sh)"
timeout 420 bash "$HERE/nvidia_vulkan.sh" "$OUT/raw" || say "no NVIDIA Vulkan device: the wgpu path will fail; CUDA still runs"
export THETA_GPU_ADAPTER=${THETA_GPU_ADAPTER:-nvidia}
{
  echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "theta_commit: $(git -C "$THETA" rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "gpu: $GPU_NAME"
  echo "runpod_pod_id: ${RUNPOD_POD_ID:-n/a}"
  echo "cpus: $(nproc)"
} > "$OUT/machine.txt"
(nvidia-smi 2>&1 || echo "no nvidia-smi") > "$OUT/raw/nvidia-smi.txt"
(vulkaninfo --summary 2>&1 || echo "vulkaninfo failed") > "$OUT/raw/vulkaninfo.txt"

say "Rust"
command -v cargo >/dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 >/dev/null 2>&1
. "$HOME/.cargo/env"
rustc --version | tee -a "$OUT/machine.txt"
cd "$THETA"
export CARGO_TARGET_DIR=/root/theta-target
FEATS=gpu-cubecl,gpu-cubecl-cuda,reference

say "build the tests (--features $FEATS)"
t0=$(date +%s)
cargo test --release --locked -p theta-postflop --features "$FEATS" --lib --no-run 2>&1 | tail -3
echo "build_seconds_tests: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"

set +e
GPU_RC=0
: > "$OUT/gpu_summary.txt"
for rt in cuda wgpu; do
  say "GPU checks: reference::gpu_tests (2 and 3 players) on CubeCL's $rt runtime"
  THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=$rt cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- reference::gpu_tests --nocapture --test-threads 1 > "$OUT/raw/gpu_tests_$rt.txt" 2>&1
  rc=$?
  echo "gpu_tests_exit_$rt: $rc" >> "$OUT/machine.txt"
  [ $rc -ne 0 ] && GPU_RC=$rc
  { echo "== CubeCL runtime $rt"; grep -E '^test |test result|ref |reference gains|refused|skipped|no CubeCL|CubeCL device' "$OUT/raw/gpu_tests_$rt.txt"; } >> "$OUT/gpu_summary.txt"
done
say "CPU checks on this machine: reference::"
( time cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- reference:: --skip gpu_tests --test-threads 4 ) > "$OUT/raw/cpu_tests.txt" 2>&1
CPU_RC=$?
set -e
grep -E '^test |test result|^real' "$OUT/raw/cpu_tests.txt" | tee "$OUT/cpu_summary.txt" || true
echo "gpu_tests_exit: $GPU_RC" >> "$OUT/machine.txt"
echo "cpu_tests_exit: $CPU_RC" >> "$OUT/machine.txt"
{
  echo "reference-solver checks: $GPU_NAME, $(nproc) vCPU, commit $(git -C "$THETA" rev-parse --short=12 HEAD)"
  echo "gpu tests exit $GPU_RC, cpu tests exit $CPU_RC"
  cat "$OUT/gpu_summary.txt"
} > "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"
say "finished in $(( ($(date +%s) - START) / 60 )) min"
