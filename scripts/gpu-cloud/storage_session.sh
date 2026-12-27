#!/usr/bin/env bash
# The CubeCL storage session (results/gpu_cubecl_storage_2026-12-21): run INSIDE an ssh pod (`runpod.sh launch --ssh`,
# image nvidia/cuda:12.8.1-base-ubuntu24.04) on a checkout copied in as /root/theta (the branch's tracked files:
# `git archive`), so a branch not yet on the public mirror can be measured.
#
#   bash /root/theta/scripts/gpu-cloud/storage_session.sh [setup|tests|timings|all]
#
# setup: packages, NVIDIA Vulkan (nvidia_vulkan.sh), Rust, the release build of the tests and cubecl_bench
# (gpu-cubecl, gpu-cubecl-cuda). tests: the CubeCL suites on CUDA and on CubeCL's wgpu runtime (Vulkan): f32, compact,
# exact bunching, 16-bit, the encoders' bits. timings: cubecl_bench, CPU against CubeCL CUDA and CubeCL Vulkan (cc_min),
# river and turn (and river_big), chip EV and exact bunching, storages f32 / compact / 16-bit; medians of 3, the paths
# rotated every repeat. Results in /root/out (copied back with scp). No key and nothing else from the Mac is needed.
set -uo pipefail
THETA=/root/theta
OUT=/root/out
STEP=${1:-all}
mkdir -p "$OUT/raw"
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
export WGPU_BACKEND=${WGPU_BACKEND:-vulkan} THETA_GPU_ADAPTER=${THETA_GPU_ADAPTER:-nvidia}
FEATS=gpu-cubecl,gpu-cubecl-cuda
say() { echo "[$(date -u +%H:%M:%S)] $*"; }

setup() {
  say "packages"
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils \
    libvulkan1 vulkan-tools mesa-vulkan-drivers pciutils zlib1g-dev libzstd-dev libxml2-dev >/dev/null
  say "NVIDIA Vulkan"
  timeout 420 bash "$THETA/scripts/gpu-cloud/nvidia_vulkan.sh" "$OUT/raw" || say "no NVIDIA Vulkan device: CUDA only"
  if ! command -v cargo >/dev/null && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
    curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 >/dev/null 2>&1
  fi
  . "$HOME/.cargo/env"
  {
    echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "gpu: $(nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>/dev/null | head -1)"
    echo "cpus: $(nproc)"
    echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
    rustc --version
  } > "$OUT/machine.txt"
  (nvidia-smi 2>&1 || true) > "$OUT/raw/nvidia-smi.txt"
  (vulkaninfo --summary 2>&1 || true) > "$OUT/raw/vulkaninfo.txt"
  cd "$THETA"
  say "build"
  local t0=$(date +%s)
  cargo build --release --locked -p theta-postflop --features "$FEATS" --example cubecl_bench 2>&1 | tail -3
  cargo test --release --locked -p theta-postflop --features "$FEATS" --lib --no-run 2>&1 | tail -3
  echo "build_seconds: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
}

tests() {
  . "$HOME/.cargo/env"
  cd "$THETA"
  say "tests: CUDA"
  THETA_GPU_TEST=1 cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- gpu_cubecl_cuda \
    --nocapture --test-threads 1 > "$OUT/raw/tests_cuda.txt" 2>&1
  echo "tests_cuda_exit: $?" >> "$OUT/machine.txt"
  say "tests: CubeCL wgpu (Vulkan)"
  THETA_GPU_TEST=1 cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- gpu_cubecl_wgpu \
    --nocapture --test-threads 1 > "$OUT/raw/tests_vulkan.txt" 2>&1
  echo "tests_vulkan_exit: $?" >> "$OUT/machine.txt"
  say "tests: the shared GPU-vs-CPU check and the locks on CubeCL (default device)"
  THETA_GPU_TEST=1 THETA_GPU_GAP_LOG="$OUT/raw/gaps.jsonl" cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- \
    gpu_check gpu_lock_tests --nocapture --test-threads 1 > "$OUT/raw/tests_check.txt" 2>&1
  echo "tests_check_exit: $?" >> "$OUT/machine.txt"
  grep -hE '^test |test result|differ|exploitability|identical' "$OUT/raw/tests_cuda.txt" "$OUT/raw/tests_vulkan.txt" "$OUT/raw/tests_check.txt" > "$OUT/tests_summary.txt" || true
}

timings() {
  local bench=$CARGO_TARGET_DIR/release/examples/cubecl_bench
  : > "$OUT/raw/runs.jsonl"
  say "timings"
  for spot in river turn river_big; do
    case $spot in river) it=600 ;; turn) it=60 ;; river_big) it=200 ;; esac
    for payoff in plain exact; do
      for st in f32 compact 16; do
        [ "$payoff/$st" = exact/16 ] && continue
        for rep in 1 2 3; do
          case $rep in 1) paths="cpu cc_cuda cc_min" ;; 2) paths="cc_cuda cc_min cpu" ;; 3) paths="cc_min cpu cc_cuda" ;; esac
          for p in $paths; do
            timeout 900 "$bench" "$spot" "$it" "$payoff" "$st" "$p" 2>>"$OUT/raw/bench_stderr.txt" | grep '^RESULT' | sed 's/^RESULT //' >> "$OUT/raw/runs.jsonl"
          done
        done
        say "  $spot $payoff $st done"
      done
    done
  done
}

case $STEP in
  setup) setup ;;
  tests) tests ;;
  timings) timings ;;
  all) setup && tests && timings ;;
esac
say "done: $STEP"
