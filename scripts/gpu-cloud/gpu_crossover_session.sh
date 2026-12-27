#!/usr/bin/env bash
# Where `auto` should take the GPU (results/gpu_crossover_2026-12-24), run INSIDE an NVIDIA container by
# scripts/gpu-cloud/runpod.sh: whole 3-way solves of 12 to 10,410 decisions on both devices (gpu3_cubecl_bench, RACE), whole
# 2-way solves on both (gpu_profile, solve and cpusolve), at two CPU thread counts within the container's quota. No ante: postflop.
set -uo pipefail
MINUTES=${THETA_BENCH_MINUTES:-40}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
# `launch --quick`: the review's runs.
JOBS=gpu_speed_jobs.sh; [ "${THETA_BENCH_QUICK:-0}" = 1 ] && JOBS=gpu_speed_review_jobs.sh
# With THETA_BENCH_SKIP_MAIN=1 too: its second session (flop types by stack, the tests again after merging main).
export REVIEW_PART=1; [ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] && REVIEW_PART=2
END=$(( $(date +%s) + MINUTES * 60 ))
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
say() { echo "[cross $(date -u +%H:%M:%S)] $*"; }

SLUG=$(nvidia-smi --query-gpu=name --format=csv,noheader | head -1 | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g')
OUT=/root/gpu_crossover_$(date -u +%Y-%m-%dT%H%M)_$SLUG
mkdir -p "$OUT/raw"
echo "$OUT" > /root/outdir

print_results() {
  local tgz=/root/$(basename "$OUT").tgz
  tar -C /root -czf "$tgz" "$(basename "$OUT")"
  echo
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
  base64 -w 0 "$tgz" | fold -w 1000
  echo
  echo "=====THETA-RESULTS-END====="
}

say "packages"
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils \
  libvulkan1 zlib1g-dev libzstd-dev libxml2-dev >/dev/null
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 >/dev/null 2>&1
. "$HOME/.cargo/env"
cd "$THETA"
{
  echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "mirror_commit: $(git rev-parse HEAD)"
  echo "launched_from: ${THETA_LAUNCHED_FROM:-unknown}"
  echo "gpu: $(nvidia-smi --query-gpu=name,driver_version,power.limit,clocks.max.sm --format=csv,noheader | head -1)"
  echo "cpus: $(nproc), quota $(cat /sys/fs/cgroup/cpu.max 2>/dev/null)"
  echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
  rustc --version
} | tee "$OUT/machine.txt"
nvidia-smi > "$OUT/raw/nvidia-smi.txt" 2>&1

say "build"
cargo build --release --locked -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --example gpu_profile --example gpu3_cubecl_bench > /root/build.log 2>&1 || tail -30 /root/build.log
bash scripts/gpu-cloud/gpu_crossover_jobs.sh "$OUT/raw" "$CARGO_TARGET_DIR/release/examples"
print_results
touch /root/session-ready
if [ "${THETA_BENCH_DEV:-0}" = 1 ]; then
  say "dev mode: up until /root/stop or the time limit"
  while [ ! -e /root/stop ] && [ "$(date +%s)" -lt "$END" ]; do sleep 5; done
  print_results
fi
say "done"
sleep $(( ${THETA_IDLE_MINUTES:-10} * 60 ))
