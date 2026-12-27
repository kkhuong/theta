#!/bin/bash
# NVIDIA checks of tournament ICM in 2-way postflop solves (results/postflop_mtt_icm_2026-12-23), against the CPU, on CubeCL's
# CUDA runtime and NVIDIA's Vulkan: payoff tables (a big field, a near-safe satellite, whole equities just under payoff::FAR,
# split pots, a bounty), answers solved with suits reduced, and whole flop solves with ICM labels.
# Run inside a Runpod GPU pod by runpod.sh:
#   runpod.sh launch --gpu "NVIDIA RTX A5000" --code --script scripts/gpu-cloud/mtt_icm_checks.sh --minutes 45 --yes
# Results: a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh prints it (runpod.sh fetch POD).
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-45}; IDLE=${THETA_IDLE_MINUTES:-5}
OUT="$THETA/results/gpu_cloud_2026-12-24_mtt_icm"; mkdir -p "$OUT/raw"
END=$(( $(date +%s) + (MINUTES - 4) * 60 ))
pack() {
  local tgz="$STATE/$(basename "$OUT").tgz"
  tar -C "$(dirname "$OUT")" -czf "$tgz" "$(basename "$OUT")"; echo "$tgz" > "$STATE/done"
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
  base64 -w 0 "$tgz" | fold -w 1000; echo; echo "=====THETA-RESULTS-END====="
}
if [ -f "$STATE/done" ]; then pack; sleep $((IDLE * 60)); exit 0; fi
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils libvulkan1 \
  vulkan-tools pciutils zlib1g-dev libzstd-dev libxml2-dev > /dev/null
(timeout 420 bash "$HERE/nvidia_vulkan.sh" "$OUT/raw" > "$OUT/raw/vulkan_setup_log.txt" 2>&1; echo "vulkan setup: $?" >> "$OUT/raw/vulkan_setup_log.txt") &
command -v cargo > /dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
. "$HOME/.cargo/env"
cd "$THETA" || exit 1
{ date -u +%Y-%m-%dT%H:%M:%SZ; git rev-parse HEAD; nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader; nproc; rustc --version; } > "$OUT/machine.txt" 2>&1
F="-p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --lib"
if ! cargo test --release --locked $F --no-run > "$OUT/raw/build.txt" 2>&1; then
  tail -20 "$OUT/raw/build.txt"; pack; sleep 120; exit 1
fi
wait
t() { # name, runtime, filters: a run that skipped, or ran no test, is not a pass
  local name=$1 rt=$2 log="$OUT/raw/$1_$2.txt" left=$((END - $(date +%s))); shift 2
  [ "$left" -gt 60 ] || { echo "$name $rt: NOT RUN (time)" | tee -a "$OUT/summary.txt"; return; }
  THETA_GPU_ADAPTER=nvidia WGPU_BACKEND=vulkan THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=$rt \
    timeout "$left" cargo test --release --locked $F -- "$@" --nocapture --test-threads 1 > "$log" 2>&1; local rc=$?
  { echo "$name $rt: exit $rc, $(grep -E '^test result' "$log" | tail -1)"; grep -E 'panicked|FAILED|[Ss]kipped' "$log" | sort | uniq -c | head -8; } | tee -a "$OUT/summary.txt"
}
for rt in cuda wgpu; do
  t payoffs $rt utility_tables_against_the_cpu
  t reduced $rt a_reduced_tournament_answer
  t flop_solve $rt gpu_flop_solve_matches_the_cpu
done
pack
sleep $((IDLE * 60))
