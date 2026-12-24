#!/bin/bash
# The default turn (averages weighted by t^4) on an NVIDIA card: CUDA against the CPU, long solves, the exploitability always
# measured by the CPU (results/averaging_weight_fast_2026-12-24/REVIEW.md). Inside a pod started by
#   runpod.sh launch --gpu "NVIDIA RTX A5000" --ssh --code --minutes 50 --yes
# from /opt/theta: scripts/gpu-cloud/averaging_default_gpu.sh. Everything lands in /root/out (copied off by runpod.sh).
# No ante: every spot starts postflop (dead money in the pot).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); cd "$HERE/../.." || exit 1
OUT=/root/out; mkdir -p "$OUT"
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never THETA_GPU_TEST=1
command -v cc > /dev/null || { apt-get update -qq; apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git zlib1g-dev libzstd-dev libxml2-dev > /dev/null; }
command -v cargo > /dev/null || [ -r "$HOME/.cargo/env" ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable > /dev/null 2>&1
. "$HOME/.cargo/env"
nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv > "$OUT/gpu.txt"
{ nproc; grep -m1 'model name' /proc/cpuinfo; } >> "$OUT/gpu.txt"
F=gpu-cubecl-cuda
echo "[default] tests"
cargo test --profile fast-test -p theta-postflop --features $F --lib -- averaging gpu_cubecl_cuda gpu3_cubecl_matches_the_cpu_river gpu_lock --nocapture --test-threads 1 > "$OUT/lib_tests.txt" 2>&1; echo "lib exit $?" | tee -a "$OUT/exit.txt"
cargo test --profile fast-test -p theta-api --features $F --test turn_default_weight --test device -- --nocapture --test-threads 1 > "$OUT/api_tests.txt" 2>&1; echo "api exit $?" | tee -a "$OUT/exit.txt"
echo "[default] solves"
cargo build --release -p theta-postflop --features $F --example averaging_bench > "$OUT/build.txt" 2>&1; echo "build exit $?" | tee -a "$OUT/exit.txt"
target/release/examples/averaging_bench gpu 3000 > "$OUT/gpu.tsv" 2> "$OUT/gpu.log"; echo "gpu exit $?" | tee -a "$OUT/exit.txt"
echo "[default] done"
