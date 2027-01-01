#!/usr/bin/env bash
# The preflop Monte Carlo kernel (theta-preflop `mc_gpu`, class `preflop.mc`; results/preflop_mc_gpu_2026-12-23) on a rented
# NVIDIA GPU, run INSIDE the container like bench_gpu.sh (same wrapper: hard time limit, results printed as a base64
# tarball between =====THETA-RESULTS-BEGIN ...===== and =====THETA-RESULTS-END=====, then idle and exit). Started by
#   scripts/gpu-cloud/runpod.sh run --script scripts/gpu-cloud/bench_mc_gpu.sh --gpu "NVIDIA GeForce RTX 4090" --cloud community --code ...
#
# It builds theta-preflop (slim: no embedded data, the engine needs none) with CubeCL's wgpu runtime (Vulkan on the NVIDIA
# driver) and its CUDA runtime, runs the kernel's tests (`THETA_GPU_TEST=1`: the log equals the safe twin's, whole runs equal
# the twin's, the run is within the CPU's run-to-run spread), then `mc_gpu_bench` on each runtime: accuracy against the CPU
# runs on every spot (chip EV and ICM, 3, 6 and 9 players, BB ante 1 bb and regular 0.125 bb, from the stack and on top)
# and speed (CPU one thread, all threads, the device; where the time goes; medians of 3, and cut into chunks of 25,000 deals), one
# run of 100 million deals against the CPU's, and with a bundle that has theta-api (`make_bundle.sh --api`) its `nash` test of
# the Monte Carlo engine's device (the enumerated engine's need the tables the bundle leaves out).
#
# Environment: THETA_BENCH_MINUTES (default 50), THETA_IDLE_MINUTES (10), THETA_BENCH_QUICK=1 (a smoke run).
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
# The CubeCL runtimes to test and time ("cuda wgpu" for the NVIDIA driver's Vulkan too, as on 2026-12-23).
RUNTIMES=${THETA_BENCH_RUNTIMES:-cuda}
START=$(date +%s)

say "packages"
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils \
  libvulkan1 vulkan-tools mesa-vulkan-drivers pciutils zlib1g-dev libzstd-dev libxml2-dev >/dev/null

GPU_NAME=$(nvidia-smi --query-gpu=name --format=csv,noheader 2>/dev/null | head -1 || true)
[ -n "$GPU_NAME" ] || GPU_NAME=unknown
SLUG=$(echo "$GPU_NAME" | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g; s/^_//; s/_$//' | cut -c1-40)
OUT="$THETA/results/gpu_cloud_$(date -u +%Y-%m-%d)_preflop_mc_$SLUG"
mkdir -p "$OUT/raw"
echo "$OUT" > "$STATE/outdir"
say "GPU: $GPU_NAME -> $OUT"

case " $RUNTIMES " in *" wgpu "*) say "NVIDIA Vulkan (nvidia_vulkan.sh)" ;; esac
if [ "${RUNTIMES#*wgpu}" = "$RUNTIMES" ]; then :; elif timeout 420 bash "$HERE/nvidia_vulkan.sh" "$OUT/raw"; then :; else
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
SLIM="--no-default-features"

say "build: tests and mc_gpu_bench (--features $FEATS, slim)"
t0=$(date +%s)
cargo build --release -p theta-preflop $SLIM --features "$FEATS,reference" --example mc_gpu_bench 2>&1 | tail -5
echo "build_seconds_bench: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
t0=$(date +%s)
cargo test --release -p theta-preflop $SLIM --features "$FEATS" --lib --no-run 2>&1 | tail -3
echo "build_seconds_tests: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
BENCH=$CARGO_TARGET_DIR/release/examples/mc_gpu_bench

set +e
for rt in $RUNTIMES; do
  say "tests on CubeCL $rt: the kernel against the safe twin and the CPU"
  THETA_CUBECL_RUNTIME=$rt THETA_GPU_TEST=1 cargo test --release -p theta-preflop $SLIM --features "$FEATS" --lib -- mc_gpu \
    --nocapture --test-threads 1 > "$OUT/raw/tests_$rt.txt" 2>&1
  echo "tests_${rt}_exit: $?" >> "$OUT/machine.txt"
  grep -E '^test |test result|preflop mc kernel on|gap' "$OUT/raw/tests_$rt.txt" | tee "$OUT/tests_${rt}_summary.txt"
done

SPOTS=all
[ "${THETA_BENCH_QUICK:-0}" = 1 ] && SPOTS=small
for rt in $RUNTIMES; do
  say "mc_gpu_bench on CubeCL $rt (spots: $SPOTS)"
  THETA_CUBECL_RUNTIME=$rt "$BENCH" --spots "$SPOTS" --seeds 6 --time-deals 2000000 --repeat 3 --chunk 25000 > "$OUT/bench_$rt.md" 2> "$OUT/raw/bench_$rt.err"
  echo "bench_${rt}_exit: $?" >> "$OUT/machine.txt"
  tail -n +1 "$OUT/bench_$rt.md" | head -40
done

RT=${RUNTIMES%% *}
say "what auto may meet on CubeCL $RT: one runout, and the length theta tune times"
THETA_CUBECL_RUNTIME=$RT "$BENCH" --spots small --no-accuracy --runouts 1 --time-deals 2000000 --repeat 3 > "$OUT/runouts1_$RT.md" 2>> "$OUT/raw/bench_$RT.err"
THETA_CUBECL_RUNTIME=$RT "$BENCH" --spots small --no-accuracy --time-deals 400000 --repeat 3 > "$OUT/tune_length_$RT.md" 2>> "$OUT/raw/bench_$RT.err"
say "a long run on CubeCL $RT: 100 million deals twice against three CPU runs of as many"
THETA_CUBECL_RUNTIME=$RT "$BENCH" --only chip6_push_bba1 --deals 100000000 --seeds 3 --device-seeds 2 --no-timing > "$OUT/long_$RT.md" 2> "$OUT/raw/long_$RT.err"
echo "long_exit: $?" >> "$OUT/machine.txt"
cat "$OUT/long_$RT.md"

if [ -d crates/theta-api ]; then
  say "the nash operation's device tests on CubeCL $RT"
  THETA_CUBECL_RUNTIME=$RT THETA_GPU_TEST=1 THETA_CACHE=off cargo test --profile fast-test -p theta-api --features "$FEATS" --test preflop_gpu -- \
    monte_carlo --nocapture --test-threads 1 > "$OUT/raw/tests_api_$RT.txt" 2>&1
  echo "tests_api_exit: $?" >> "$OUT/machine.txt"
  grep -E '^test |test result|panicked|^error' "$OUT/raw/tests_api_$RT.txt" | tee "$OUT/tests_api_${RT}_summary.txt"
fi
set -e

{
  echo "theta preflop Monte Carlo on the GPU: $GPU_NAME, $(nproc) vCPU, commit $(git -C "$THETA" rev-parse --short=12 HEAD)"
  for rt in $RUNTIMES; do
    echo "tests $rt: exit $(grep "^tests_${rt}_exit" "$OUT/machine.txt" | cut -d' ' -f2); bench $rt: exit $(grep "^bench_${rt}_exit" "$OUT/machine.txt" | cut -d' ' -f2)"
  done
} > "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"
say "finished in $(( ($(date +%s) - START) / 60 )) min"
