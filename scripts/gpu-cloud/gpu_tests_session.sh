#!/usr/bin/env bash
# The GPU tests on a real NVIDIA card, run INSIDE the container by scripts/gpu-cloud/runpod.sh: every CUDA test of theta-postflop,
# dead-card rivers and feature pairs too (what a merge with main must pass), then a few timings. No ante: postflop.
set -uo pipefail
MINUTES=${THETA_BENCH_MINUTES:-40}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
# `launch --quick`: the review's runs.
JOBS=gpu_speed_jobs.sh; [ "${THETA_BENCH_QUICK:-0}" = 1 ] && JOBS=gpu_speed_review_jobs.sh
# With THETA_BENCH_SKIP_MAIN=1 too: its second session (flop types by stack, the tests again after merging main).
export REVIEW_PART=1; [ "${THETA_BENCH_SKIP_MAIN:-0}" = 1 ] && REVIEW_PART=2
END=$(( $(date +%s) + MINUTES * 60 ))
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
say() { echo "[tests $(date -u +%H:%M:%S)] $*"; }

SLUG=$(nvidia-smi --query-gpu=name --format=csv,noheader | head -1 | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g')
OUT=/root/gpu_tests_$(date -u +%Y-%m-%dT%H%M)_$SLUG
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
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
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
FEATS=gpu-cubecl,gpu-cubecl-cuda
# One after the other: both unpack the same LLVM into ~/.local/share/tracel, and two at once corrupt it.
CARGO_TARGET_DIR=/root/test-target cargo test --profile fast-test --locked -p theta-postflop --features $FEATS --lib --no-run > /root/build_tests.log 2>&1
cargo build --release --locked -p theta-postflop --features $FEATS --example cubecl_bench > /root/build.log 2>&1
T=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' /root/build_tests.log)
[ -n "$T" ] || tail -30 /root/build_tests.log
say "tests"
export THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=cuda
(cd crates/theta-postflop; timeout 1200 "$T" gpu_cubecl_cuda gpu3_ gpu_multiway gpu_dead_rivers gpu_feature_pairs gpu_check gpu_fault gpu_lock gpu_unreached gpu_kernel df_acc realize::tests::gpu_flop \
  --test-threads 1 --nocapture > "$OUT/raw/tests_cuda.txt" 2>&1; echo "tests exit $?" >> "$OUT/raw/tests_cuda.txt")
say "timings"
for r in 1 2 3; do for s in "river 3000" "turn 400" "turn_big 60" "flop 40"; do
  timeout 100 "$CARGO_TARGET_DIR/release/examples/cubecl_bench" $s plain f32 cc_cuda 2>&1 | grep '^RESULT ' >> "$OUT/raw/timings.txt"
done; done
print_results
touch /root/session-ready
if [ "${THETA_BENCH_DEV:-0}" = 1 ]; then
  say "dev mode: up until /root/stop or the time limit"
  while [ ! -e /root/stop ] && [ "$(date +%s)" -lt "$END" ]; do sleep 5; done
  print_results
fi
say "done"
sleep $(( ${THETA_IDLE_MINUTES:-10} * 60 ))
