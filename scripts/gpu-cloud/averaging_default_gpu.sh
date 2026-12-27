#!/bin/bash
# The default turn (averages weighted by t^4) on an NVIDIA card: CUDA against the CPU, long solves, the exploitability always
# measured by the CPU (results/averaging_weight_fast_2026-12-24/REVIEW.md). Inside a pod started by
#   runpod.sh run --gpu "NVIDIA RTX A5000" --code --script scripts/gpu-cloud/averaging_default_gpu.sh --minutes 50 --yes
# Results: a base64 tarball between the THETA-RESULTS markers, as averaging_fast.sh does.
# No ante: every spot starts postflop (dead money in the pot).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); cd "$HERE/../.." || exit 1
OUT="$PWD/results/gpu_cloud_averaging_default"; mkdir -p "$OUT"
STATE=/root/theta-bench; mkdir -p "$STATE"; IDLE=${THETA_IDLE_MINUTES:-10}
pack() {
  local tgz; tgz="$STATE/$(basename "$OUT").tgz"
  tar -C "$(dirname "$OUT")" -czf "$tgz" "$(basename "$OUT")"; echo "$tgz" > "$STATE/done"
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
  base64 -w 0 "$tgz" | fold -w 1000; echo; echo "=====THETA-RESULTS-END====="
}
if [ -f "$STATE/done" ]; then pack; sleep $((IDLE * 60)); exit 0; fi
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never THETA_GPU_TEST=1
# Always: the pod's health check installs a compiler and nothing else, and the CUDA build links the rest.
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git zlib1g-dev libzstd-dev libxml2-dev > /dev/null
command -v cargo > /dev/null || [ -r "$HOME/.cargo/env" ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
. "$HOME/.cargo/env"
nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv > "$OUT/gpu.txt"
{ nproc; grep -m1 'model name' /proc/cpuinfo; } >> "$OUT/gpu.txt"
F=gpu-cubecl-cuda
echo "[default] tests"
cargo test --profile fast-test -p theta-postflop --features $F --lib -- averaging gpu_cubecl_cuda gpu3_cubecl_matches_the_cpu_river gpu_lock --nocapture --test-threads 1 > "$OUT/lib_tests.txt" 2>&1; code=$?; grep -E "^test |test result|panicked|^error" "$OUT/lib_tests.txt"; echo "lib exit $code" | tee -a "$OUT/exit.txt"
cargo test --profile fast-test -p theta-api --features $F --test turn_default_weight --test device -- --nocapture --test-threads 1 > "$OUT/api_tests.txt" 2>&1; code=$?; grep -E "^test |test result|panicked|^error|exploitability|long:" "$OUT/api_tests.txt"; echo "api exit $code" | tee -a "$OUT/exit.txt"
echo "[default] solves"
cargo build --release -p theta-postflop --features $F --example averaging_bench > "$OUT/build.txt" 2>&1; echo "build exit $?" | tee -a "$OUT/exit.txt"
target/release/examples/averaging_bench gpu 3000 > "$OUT/gpu.tsv" 2> "$OUT/gpu.log"; echo "gpu exit $?" | tee -a "$OUT/exit.txt"
pack
echo "[default] done"
sleep $((IDLE * 60))
