#!/usr/bin/env bash
# The CubeCL prototype of the subtree kernel on a rented NVIDIA GPU (results/gpu_cubecl_2026-12-20), run INSIDE the
# container like bench_gpu.sh (same wrapper: hard time limit, results printed as a base64 tarball between
# =====THETA-RESULTS-BEGIN ...===== and =====THETA-RESULTS-END=====, then idle and exit). Started by
#   scripts/gpu-cloud/runpod.sh run --script scripts/gpu-cloud/bench_cubecl.sh --gpu "NVIDIA GeForce RTX 4090" --cloud community ...
#
# It builds `cubecl_bench` with the hand-written WGSL kernel (gpu-wgpu) and the CubeCL kernel on CubeCL's wgpu runtime
# (WGSL through naga, on a device Theta requests: cc_min) and its CUDA runtime (gpu-cubecl-cuda: LLVM NVPTX, PTX loaded by
# the driver), runs the CubeCL differential tests, then times every path on the same spots: medians of 3, the paths
# rotated every repeat, each run a fresh process.
#
# Environment: THETA_BENCH_MINUTES (default 50), THETA_IDLE_MINUTES (10), THETA_BENCH_QUICK=1 (a smoke run),
# THETA_BENCH_DEV=1 (warm the build, then wait for /root/dev-go: sources patched and built through the exec API first).
# No ante anywhere: every spot is postflop, no ante; the dead money is in the pot.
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
OUT="$THETA/results/gpu_cubecl_cloud_$(date -u +%Y-%m-%d)_$SLUG"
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
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
fi
. "$HOME/.cargo/env"
rustc --version | tee -a "$OUT/machine.txt"
cd "$THETA"
export CARGO_TARGET_DIR=/root/theta-target
# No gpu-cubecl-spirv: its Vulkan device request (every adapter feature, through ash) fails on Runpod's partly mounted
# NVIDIA driver; cc_min (a device Theta requests, WGSL) is the CubeCL Vulkan path here.
FEATS=gpu-wgpu,gpu-cubecl,gpu-cubecl-cuda

if [ "${THETA_BENCH_DEV:-0}" = 1 ]; then
  # Dev mode (iterating on the kernel through `POST /v2/pods/{id}/exec`): warm the build, then wait for /root/dev-go;
  # meanwhile sources can be patched and built in place. Then the tests and timings below run on what is there.
  say "dev mode: warming the build, then waiting for /root/dev-go"
  cargo build --release --locked -p theta-postflop --features "$FEATS" --example cubecl_bench > /root/dev-build.log 2>&1 || true
  touch /root/dev-ready
  while [ ! -f /root/dev-go ]; do sleep 10; done
fi

say "build: cubecl_bench and the tests (--features $FEATS)"
t0=$(date +%s)
cargo build --release --locked -p theta-postflop --features "$FEATS" --example cubecl_bench 2>&1 | tail -5
echo "build_seconds_bench: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
t0=$(date +%s)
cargo test --release --locked -p theta-postflop --features "$FEATS" --lib --no-run 2>&1 | tail -3
echo "build_seconds_tests: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
ls -l "$CARGO_TARGET_DIR/release/examples/cubecl_bench" | awk '{print "bench_binary_bytes: " $5}' >> "$OUT/machine.txt"
BENCH=$CARGO_TARGET_DIR/release/examples/cubecl_bench

say "correctness: the CubeCL kernel against the CPU kernel and the hand-written WGSL kernel"
set +e
THETA_GPU_TEST=1 cargo test --release --locked -p theta-postflop --features "$FEATS" --lib -- gpu_cubecl_cuda \
  --nocapture --test-threads 1 > "$OUT/raw/tests.txt" 2>&1
TESTS_RC=$?
set -e
grep -E '^test |test result|bits|gap' "$OUT/raw/tests.txt" | tee "$OUT/tests_summary.txt" || true
echo "tests_exit: $TESTS_RC" >> "$OUT/machine.txt"

iters() {
  if [ "${THETA_BENCH_QUICK:-0}" = 1 ]; then echo 20; return; fi
  case $1 in river_polar) echo 5000 ;; river) echo 1000 ;; river_big) echo 300 ;; river_wide) echo 300 ;; turn) echo 100 ;; esac
}
SPOTS="river river_big river_wide river_polar turn"
[ "${THETA_BENCH_QUICK:-0}" = 1 ] && SPOTS="river turn"
PATHS="wgpu cc_min cc_cuda"
: > "$OUT/raw/runs.jsonl"
say "speed: medians of 3, the paths rotated every repeat"
[ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] && say "THETA_BENCH_SKIP_MAIN=1: only the A/B below"
for s in $SPOTS; do
  [ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] && break
  for st in f32 li; do
    for rep in 1 2 3; do
      set -- $PATHS
      k=$(( (rep - 1) % $# ))
      order="${*:k+1} ${*:1:k}"
      for p in $order cpu; do
        [ "$p" = cpu ] && [ "$rep" != 1 ] && continue
        label="${s}_${st}_${p}_$rep"
        if "$BENCH" "$s" "$(iters "$s")" plain "$st" "$p" > "$OUT/raw/$label.txt" 2>&1; then :; else echo "status $?" >> "$OUT/raw/$label.txt"; fi
        grep '^RESULT ' "$OUT/raw/$label.txt" | sed 's/^RESULT //' | jq -c --arg r "$rep" '. + {rep: ($r | tonumber)}' >> "$OUT/raw/runs.jsonl" || true
        grep '^RESULT ' "$OUT/raw/$label.txt" | sed 's/^RESULT //' | jq -r '"  \(.spot) \(.storage) \(.path): \(.ms_per_iter) ms/it, gain \(.gain_pct), bits \(.bits) \(.error)"' || true
      done
    done
  done
done

say "A/B: CubeCL variants (THETA_CUBECL_UNCHECKED=1: unchecked launch; THETA_CUBECL_PLANE=1: plane-op sweep)"
for s in $SPOTS; do
  for rep in 1 2 3; do
    for v in "cc_cuda 1 0" "cc_cuda 0 1" "cc_cuda 1 1" "cc_min 0 1" "wgpu 0 0"; do
      set -- $v
      label="${s}_ab_${1}_p$2_u$3_$rep"
      THETA_CUBECL_PLANE=$2 THETA_CUBECL_UNCHECKED=$3 "$BENCH" "$s" "$(iters "$s")" plain f32 "$1" > "$OUT/raw/$label.txt" 2>&1 || true
      grep '^RESULT ' "$OUT/raw/$label.txt" | sed 's/^RESULT //' | jq -c --arg r "$rep" --arg p "$2" --arg u "$3" '. + {rep: ($r | tonumber), plane: ($p | tonumber), unchecked: ($u | tonumber)}' >> "$OUT/raw/ab.jsonl" || true
    done
  done
done

{
  echo "theta CubeCL benchmark: $GPU_NAME, $(nproc) vCPU, commit $(git -C "$THETA" rev-parse --short=12 HEAD)"
  echo "postflop, no ante; dead money in the pot (1000 chips; river_polar 100). ms per iteration, median of 3."
  jq -s -r 'group_by([.spot, .storage, .path]) | .[] | {k: "\(.[0].spot) \(.[0].storage) \(.[0].path)",
      ms: ([.[].ms_per_iter | select(. != null)] | sort | .[(length / 2 | floor)]), gain: .[0].gain_pct, bits: .[0].bits,
      cold: .[0].build_cold_ms, err: ((.[0].error // "") | .[0:80])} | "\(.k)\t\(.ms)\t\(.gain)\t\(.bits)\t\(.cold)\t\(.err)"' \
    "$OUT/raw/runs.jsonl"
  echo "tests: exit $TESTS_RC"
} > "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"
say "finished in $(( ($(date +%s) - START) / 60 )) min"
