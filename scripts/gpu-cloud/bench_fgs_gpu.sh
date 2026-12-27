#!/usr/bin/env bash
# FGS's threshold solver on the GPU (theta-preflop `fgs::gpu`, class `preflop.fgs`; results/fgs_gpu_2026-12-24) on a rented
# NVIDIA GPU, run INSIDE the container like bench_mc_gpu.sh (hard time limit, results printed as a base64 tarball, then idle
# and exit). Started by
#   THETA_BUNDLE_EXAMPLES="fgs_bench fgs_gpu_bench" scripts/gpu-cloud/make_bundle.sh /tmp/fgs.tgz
#   scripts/gpu-cloud/runpod.sh run --script scripts/gpu-cloud/bench_fgs_gpu.sh --bundle /tmp/fgs.tgz --gpu "NVIDIA GeForce RTX 4090" ...
#
# The three-way table (data/3wh.tdat, 23 MB, public) comes from the public mirror, checked by its SHA-256. Then the kernel's
# tests on CUDA and Vulkan, the microbenchmarks (fgs_gpu_bench: ICM states and the threshold step against one core), and
# whole FGS trees (fgs_bench) on the CPU with every thread and with one, and on the device, every end equity compared.
#
# Environment: THETA_BENCH_MINUTES (default 50), THETA_IDLE_MINUTES (10), THETA_BENCH_QUICK=1 (whole trees only).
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
  say "theta FGS GPU benchmark: hard limit ${MINUTES} min for the work, then ${IDLE} min idle"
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
OUT="$THETA/results/gpu_cloud_$(date -u +%Y-%m-%d)_preflop_fgs_$SLUG"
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
export THETA_DATA_DIR="$THETA/crates/theta-preflop/data"
say "the three-way table"
curl -fsS -o "$THETA_DATA_DIR/3wh.tdat" https://raw.githubusercontent.com/kkhuong/theta/main/crates/theta-preflop/data/3wh.tdat
echo "333811abb29e18688e130cd02b75de2a708a90e4312b01e4ee5bba8aec390d99  $THETA_DATA_DIR/3wh.tdat" | sha256sum -c -

say "build (--features $FEATS, slim)"
t0=$(date +%s)
cargo build --release -p theta-preflop $SLIM --features "$FEATS" --example fgs_bench --example fgs_gpu_bench 2>&1 | tail -4
echo "build_seconds_bench: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
BIN=$CARGO_TARGET_DIR/release/examples

set +e
"$BIN/fgs_bench" tables 0 1 > "$OUT/raw/tables.txt" 2>&1; tail -2 "$OUT/raw/tables.txt"
if [ "${THETA_BENCH_QUICK:-0}" != 1 ]; then
  say "microbenchmarks on cuda"
  THETA_CUBECL_RUNTIME=cuda timeout 400 "$BIN/fgs_gpu_bench" thresholds 2>&1 | tee "$OUT/micro_cuda.txt"
fi
one() { # name, spot, depth, repeats, then VAR=value ...
  local name=$1 spot=$2 depth=$3 reps=$4; shift 4
  env FGS_BENCH_DUMP="$OUT/raw/$name.dump" "$@" timeout 300 "$BIN/fgs_bench" "$spot" "$depth" "$reps" > "$OUT/raw/$name.txt" 2>&1 || echo "$name FAILED" | tee -a "$OUT/whole.txt"
  sed "s/^/$name: /" "$OUT/raw/$name.txt" | tee -a "$OUT/whole.txt"
}
say "whole trees (CUDA: the hands per batch a real solve asks for, 64 per thread; all: every batch, half: half as many)"
MIN=$((64 * $("$BIN/fgs_bench" icm 6 1 | sed 's/.*threads=\([0-9]*\).*/\1/')))
echo "min hands $MIN" >> "$OUT/machine.txt"
CUDA="THETA_FGS_DEVICE=gpu THETA_CUBECL_RUNTIME=cuda"
# The depths automatic depth gives (3 with 2-4 players, 2 with 5-7), then the big trees.
SPOTS=("ft3 3 9" "ft4 3 9" "ft6 2 9" "ft7 2 5" "ft9 2 3" "ft6 3 3")
[ "${THETA_BENCH_QUICK:-0}" = 1 ] || SPOTS+=("ft9 1 3" "ft8nl 2 3" "ft6ko 2 3")
for s in "${SPOTS[@]}"; do
  set -- $s
  one "cpu_$1_$2" $1 $2 $3 THETA_FGS_DEVICE=cpu
  one "cuda_f64_$1_$2" $1 $2 $3 $CUDA FGS_BENCH_MIN_HANDS=$MIN
  one "cuda_half_$1_$2" $1 $2 $3 $CUDA FGS_BENCH_MIN_HANDS=$((MIN / 2))
  one "cuda_all_$1_$2" $1 $2 $3 $CUDA FGS_BENCH_MIN_HANDS=1
  one "vulkan_f64_$1_$2" $1 $2 3 THETA_FGS_DEVICE=gpu THETA_CUBECL_RUNTIME=wgpu THETA_FGS_PRECISION=f64 FGS_BENCH_MIN_HANDS=$MIN
done
say "largest gap of every end equity to the CPU's"
for f in "$OUT"/raw/cuda_*.dump "$OUT"/raw/vulkan_*.dump; do
  c=cpu_$(basename "$f" .dump | sed -E 's/^[a-z]+_[a-z0-9]+_//')
  paste -d' ' "$OUT/raw/$c.dump" "$f" | awk -v n="$(basename "$f" .dump)" '$1 != "pool" { d = $1 - $2; if (d < 0) d = -d; if (d > m) m = d; if ($1 != $2) k++; t++ } END { printf "%s: %d of %d differ in print, largest gap %.3e\n", n, k, t, m }'
done | tee "$OUT/gaps.txt"
gzip -f "$OUT"/raw/*.dump
for rt in $([ "${THETA_BENCH_QUICK:-0}" = 1 ] || echo wgpu cuda); do
  say "tests on $rt"
  THETA_CUBECL_RUNTIME=$rt THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop $SLIM --features "$FEATS" --lib -- fgs::gpu --nocapture --test-threads 1 > "$OUT/raw/tests_$rt.txt" 2>&1
  echo "tests_${rt}_exit: $?" >> "$OUT/machine.txt"
  grep -E '^test |test result|players|panicked' "$OUT/raw/tests_$rt.txt" | tee "$OUT/tests_$rt.txt"
done
set -e
grep -h median "$OUT/whole.txt" > "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"
say "finished in $(( ($(date +%s) - START) / 60 )) min"
