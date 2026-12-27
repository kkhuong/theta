#!/usr/bin/env bash
# The 3-player CubeCL job (results/gpu_3way_cubecl_2026-12-21): run INSIDE an ssh pod started by the shared launcher
# with the code (`runpod.sh launch --gpu "NVIDIA GeForce RTX 4090" --ssh --code --minutes N --yes`: /opt/theta).
#
#   bash scripts/gpu-cloud/gpu3way_session.sh [setup|tests|split|timings|solves|all]
#
# setup: packages, NVIDIA Vulkan (nvidia_vulkan.sh), Rust, the release build of the tests and gpu3_cubecl_bench
# (gpu-cubecl, gpu-cubecl-cuda). tests: the shared 3-way checks (gpu_multiway_check: every terminal against
# Terminal::eval, solves against the CPU, determinism) and the double-float canary on CUDA and on CubeCL's wgpu runtime
# (Vulkan), with double-float (default) and compensated f32 terminal sums. timings: gpu3_cubecl_bench per class (river,
# turn, flop, label, label_wide) on CUDA against the pod's CPU on every core and on one thread (read machine.txt),
# with a per-kernel profile. Results in /root/out (scp them back). Chip EV, no ante (postflop spots; the dead money is
# in the pot).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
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
  cargo build --release --locked -p theta-postflop --features "$FEATS" --example gpu3_cubecl_bench 2>&1 | tail -3
  cargo test --release --locked -p theta-postflop --features "$FEATS" --lib --no-run 2>&1 | tail -3
  echo "build_seconds: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
}

tests() {
  . "$HOME/.cargo/env"
  cd "$THETA"
  rm -f "$OUT"/raw/tests_*.txt
  for rt in cuda wgpu; do
    for df in 1 0; do
      say "tests: $rt, double-float $df"
      THETA_CUBECL_RUNTIME=$rt THETA_GPU3_DF=$df cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- \
        gpu3_cubecl gpu_df gpu3_router auto_needs --nocapture --test-threads 1 > "$OUT/raw/tests_${rt}_df$df.txt" 2>&1
      echo "tests_${rt}_df${df}_exit: $?" >> "$OUT/machine.txt"
    done
  done
  grep -hE '^test |test result|terminals .* checked|gpu3-vs-cpu|contract|refused|router|bits|panicked' "$OUT"/raw/tests_*.txt > "$OUT/tests_summary.txt" || true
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

# The kernel for terminals with at most two hands live (SPLIT=0: the three-hand kernel takes them too), in turns.
split() {
  local bench=$CARGO_TARGET_DIR/release/examples/gpu3_cubecl_bench
  for class in river river_growing turn flop label label_wide; do
    case $class in river*) it=200 ;; turn) it=20 ;; *) it=5 ;; esac
    for rep in 1 2 3; do
      for sp in 1 0; do
        say "split $sp: $class rep $rep"
        SPLIT=$sp THETA_CUBECL_RUNTIME=cuda CPU=0 PROFILE=1 timeout 600 "$bench" "$class" "$it" 2>&1 | sed "s/^/split=$sp /" >> "$OUT/raw/split_$class.txt"
      done
    done
  done
}

# Whole solves (set-up, iterations, write-back) against the CPU's, the numbers `auto_min_decisions` rests on.
solves() {
  local bench=$CARGO_TARGET_DIR/release/examples/gpu3_cubecl_bench
  for x in river:500 river_big:500 turn_mid:300 turn:200 flop:60 label:60 label_wide:60; do
    say "solve $x"
    SOLVE=${x#*:} THETA_CUBECL_RUNTIME=cuda timeout 1800 "$bench" "${x%%:*}" 2>&1 | tee -a "$OUT/raw/solves.txt"
  done
}

case $STEP in
  split) split ;;
  solves) solves ;;
  setup) setup ;;
  tests) tests ;;
  timings) timings ;;
  all) setup && tests && timings ;;
esac
say "done: $STEP"
