#!/usr/bin/env bash
# The 3-player CubeCL session (results/gpu_3way_cubecl_2026-12-21): run INSIDE an ssh pod (`runpod.sh launch --ssh`,
# image nvidia/cuda:12.8.1-base-ubuntu24.04) on a checkout copied in as /root/theta (the branch's tracked files:
# `git archive`), so a branch not yet on the public mirror can be tested and measured.
#
#   bash /root/theta/scripts/gpu-cloud/gpu3way_session.sh [setup|tests|timings|all]
#
# setup: packages, NVIDIA Vulkan (nvidia_vulkan.sh), Rust, the release build of the tests and gpu3_cubecl_bench
# (gpu-cubecl, gpu-cubecl-cuda). tests: the 3-way CubeCL checks (every terminal against Terminal::eval, solves against
# the CPU, determinism) on CUDA and on CubeCL's wgpu runtime (Vulkan), double-float and f32 terminal sums. timings:
# gpu3_cubecl_bench per class (river, turn, flop, label, label_wide) on CUDA against the CPU on every core and on one
# thread (the pod's CPU: read machine.txt), double-float and f32, with a per-kernel profile. Results in /root/out
# (copied back with scp). No key and nothing else from the Mac is needed. Chip EV, no ante (postflop spots; the dead
# money is in the pot).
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
    curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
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
  cargo build --release --locked -p theta-postflop --features "$FEATS" --example gpu3_cubecl_bench 2>&1 | tail -3
  cargo test --release --locked -p theta-postflop --features "$FEATS" --lib --no-run 2>&1 | tail -3
  echo "build_seconds: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
}

tests() {
  . "$HOME/.cargo/env"
  cd "$THETA"
  for rt in cuda wgpu; do
    for df in 1 0; do
      say "tests: $rt, double-float $df"
      THETA_CUBECL_RUNTIME=$rt THETA_GPU3_DF=$df cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- \
        gpu3_cubecl --nocapture --test-threads 1 > "$OUT/raw/tests_${rt}_df$df.txt" 2>&1
      echo "tests_${rt}_df${df}_exit: $?" >> "$OUT/machine.txt"
    done
  done
  grep -hE '^test |test result|terminals .* checked|gpu3-vs-cpu|bits|panicked' "$OUT"/raw/tests_*.txt > "$OUT/tests_summary.txt" || true
}

timings() {
  local bench=$CARGO_TARGET_DIR/release/examples/gpu3_cubecl_bench
  say "timings"
  for class in river turn flop label label_wide; do
    case $class in river) it=200 ;; turn) it=20 ;; flop) it=5 ;; label | label_wide) it=3 ;; esac
    for df in 1 0; do
      for rep in 1 2 3; do
        local cpu=0
        [ "$df" = 1 ] && [ "$rep" = 1 ] && cpu=1
        say "  $class df $df rep $rep"
        THETA_CUBECL_RUNTIME=cuda THETA_GPU3_DF=$df CPU=$cpu PROFILE=$([ "$rep" = 1 ] && echo 1 || echo 0) \
          timeout 1800 "$bench" "$class" "$it" 2 >> "$OUT/raw/bench_${class}_df$df.txt" 2>&1
        echo "---" >> "$OUT/raw/bench_${class}_df$df.txt"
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
