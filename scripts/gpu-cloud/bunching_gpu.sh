#!/bin/bash
# Marginal bunching on an NVIDIA GPU (results/bunching_default_2026-12-24): the agreement tests against the CPU on CUDA (heads-up
# in every storage, 3 players, the routing), the API's own GPU test, then whole solves without and with bunching on the GPU
# and on the pod's CPU (examples/bunching_default_check.rs). Run inside a Runpod pod by runpod.sh:
#   THETA_POD_IMAGE=nvidia/cuda:12.8.1-base-ubuntu24.04 runpod.sh run --gpu "NVIDIA GeForce RTX 4090" --cloud community \
#     --code --script scripts/gpu-cloud/bunching_gpu.sh --minutes 60 --yes
# Results: a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh prints them. Postflop spots, no ante; the
# folds are the 8-max charts' (GTO Wizard ChipEV, BB ante 1bb).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-60}; IDLE=${THETA_IDLE_MINUTES:-5}
OUT="$THETA/results/gpu_cloud_bunching_marginal"; [ "${THETA_BENCH_QUICK:-0}" = 1 ] && OUT="${OUT}_3way"; mkdir -p "$OUT/raw"
END=$(( $(date +%s) + (MINUTES - 4) * 60 ))
say() { echo "[bunching $(date -u +%H:%M:%S)] $*"; }
pack() {
  local tgz="$STATE/$(basename "$OUT").tgz"
  tar -C "$(dirname "$OUT")" -czf "$tgz" "$(basename "$OUT")"; echo "$tgz" > "$STATE/done"
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
  base64 -w 0 "$tgz" | fold -w 1000; echo; echo "=====THETA-RESULTS-END====="
}
if [ -f "$STATE/done" ]; then pack; sleep $((IDLE * 60)); exit 0; fi
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
export THETA_CUBECL_RUNTIME=cuda THETA_GPU_TEST=1 THETA_TUNE=off
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git zlib1g-dev libzstd-dev libxml2-dev libvulkan1 > /dev/null
command -v cargo > /dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
. "$HOME/.cargo/env"
cd "$THETA" || exit 1
{ date -u +%Y-%m-%dT%H:%M:%SZ; nvidia-smi --query-gpu=name,driver_version --format=csv,noheader; nproc; grep -m1 'model name' /proc/cpuinfo; free -g | sed -n 2p; rustc --version; } > "$OUT/machine.txt" 2>&1
F=gpu-cubecl,gpu-cubecl-cuda
step() { # name, command...: its output in raw/, its exit code in steps.txt, never past the time
  local name=$1 left=$((END - $(date +%s))); shift
  [ "$left" -gt 30 ] || { echo "$name skipped: time" >> "$OUT/steps.txt"; return 1; }
  local t0=$(date +%s); timeout "$left" "$@" > "$OUT/raw/$name.txt" 2>&1; local rc=$?
  echo "$name exit $rc, $(( $(date +%s) - t0 )) s" | tee -a "$OUT/steps.txt"
  [ $rc = 0 ] || tail -15 "$OUT/raw/$name.txt"
  return $rc
}
step build_tests cargo test --release --locked -p theta-postflop --features $F --lib --no-run || { pack; sleep 60; exit 1; }
# --quick: only the 3-player bunching test.
if [ "${THETA_BENCH_QUICK:-0}" = 1 ]; then
  step test_3way cargo test --release --locked -p theta-postflop --features $F --lib -- gpu3_cubecl_matches_the_cpu_with_bunching --nocapture --test-threads 1
  pack; sleep 120; exit 0
fi
step tests_cuda cargo test --release --locked -p theta-postflop --features $F --lib -- cuda_marginal_bunching gpu3_cubecl_matches_the_cpu_with_bunching gpu3_cubecl_matches_the_cpu gpu_kernel bunching_spots --nocapture --test-threads 1
step build_api cargo build --release --locked -p theta-api --features $F --example bunching_default_check
B=$CARGO_TARGET_DIR/release/examples/bunching_default_check
[ -x "$B" ] && {
  CHECK_DEVICE=gpu_only step solves_gpu "$B" "$OUT/solves_gpu.json"
  CHECK_DEVICE=cpu step solves_cpu "$B" "$OUT/solves_cpu.json"
}
step tests_api cargo test --release --locked -p theta-api --features $F --test gpu -- bunching --nocapture
pack
say "done"
sleep $((IDLE * 60))
