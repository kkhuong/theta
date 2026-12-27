#!/usr/bin/env bash
# The GPU tests on a real NVIDIA card, run INSIDE the container by scripts/gpu-cloud/runpod.sh: the CUDA tests of theta-postflop
# and theta-preflop (what a merge must pass), a few timings, then theta-api's GPU tests while the time lasts. No ante: postflop.
set -uo pipefail
MINUTES=${THETA_BENCH_MINUTES:-60}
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

# One build after the other: each unpacks the same LLVM into ~/.local/share/tracel, and two at once corrupt it.
export CARGO_TARGET_DIR=/root/test-target THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=cuda THETA_DEVICE_WARNINGS=off
left() { echo $(( END - $(date +%s) )); }
suite() { # NAME PACKAGE FEATURE TARGETS -- FILTERS
  local name=$1 p=$2 f=$3; shift 3
  say "$name"
  timeout "$(left)" cargo test --profile fast-test --locked --no-fail-fast -p "$p" --features "$f" "$@" --nocapture --test-threads 1 > "$OUT/raw/$name.txt" 2>&1
  echo "exit $?" >> "$OUT/raw/$name.txt"
  grep -aE "FAILED|^test result|^exit|^error" "$OUT/raw/$name.txt" | cut -c1-200
}
suite postflop theta-postflop gpu-cubecl,gpu-cubecl-cuda --lib -- gpu_cubecl_cuda gpu3_ gpu_multiway gpu_dead_rivers gpu_feature_pairs gpu_check gpu_fault gpu_lock gpu_unreached gpu_kernel df_acc \
  cuda_averaging other_averaging realize::tests::gpu_flop
suite preflop theta-preflop gpu-cubecl,gpu-cubecl-cuda --lib -- mc_gpu nash_gpu fgs::gpu cubecl
say "timings"
timeout "$(left)" cargo build --release --locked -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --example cubecl_bench > /root/build.log 2>&1
BENCH=$CARGO_TARGET_DIR/release/examples/cubecl_bench
for r in 1 2 3; do for s in "river 3000" "turn 400" "turn_big 60" "flop 40"; do
  timeout 100 "$BENCH" $s plain f32 cc_cuda 2>&1 | grep '^RESULT ' >> "$OUT/raw/timings.txt"
done; done
# The packed rows' encoders (16 bits, compact; f32, which has none, as the control) with their storage barrier and as they were without it: built
# side by side, run in turn (scripts/gpu-encoder-barrier-ab.sh for a machine with this repository's history, which a pod has not).
# Without: the `sync_storage` lines of encode8 and encode16 taken out where they stand beside the workgroup barriers (3 and 5), made
# workgroup barriers where they took one's place. No such line in the tree: only the timings after.
K=crates/theta-postflop/src/gpu_cubecl.rs
barriers() { awk '
  /^fn encode(8|16)\(/ { n = /encode16/ ? 5 : 3; at = 1; k = 0; m = 0 }
  at { line[k++] = $0; if (/sync_(cube|storage)\(\)/) m++
       if (/^}/) { for (i = 0; i < k; i++) { if (line[i] ~ /sync_storage\(\)/) { if (m > n) { m--; continue } sub(/sync_storage/, "sync_cube", line[i]) } print line[i] } at = 0 }
       next }
  { print }' "$1"; }
cp "$BENCH" /root/bench_after; cp "$K" /root/kernel_after.rs; barriers "$K" > /root/kernel_before.rs
RUNS=after
if ! cmp -s "$K" /root/kernel_before.rs; then
  cp /root/kernel_before.rs "$K"
  timeout "$(left)" cargo build --release --locked -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --example cubecl_bench >> /root/build.log 2>&1 && cp "$BENCH" /root/bench_before && RUNS="before after"
  cp /root/kernel_after.rs "$K"
fi
for r in 1 2 3; do for s in "turn 400" "flop 40"; do for storage in f32 16 compact; do for b in $RUNS; do
  timeout 60 "/root/bench_$b" $s plain $storage cc_cuda 2>&1 | grep '^RESULT ' | sed "s/^/$b /" >> "$OUT/raw/timings_barrier.txt"
done; done; done; done
suite api theta-api gpu-cubecl,gpu-cubecl-cuda --test gpu_multiway_payoffs --test gpu_multiway_brute --test multiway_bunching --test postflop_bunching --test gpu --test preflop_gpu --test preflop_mc_gpu --test fgs_gpu --test device --test flop_default_weight --
print_results
touch /root/session-ready
if [ "${THETA_BENCH_DEV:-0}" = 1 ]; then
  say "dev mode: up until /root/stop or the time limit"
  while [ ! -e /root/stop ] && [ "$(date +%s)" -lt "$END" ]; do sleep 5; done
  print_results
fi
say "done"
sleep $(( ${THETA_IDLE_MINUTES:-10} * 60 ))
