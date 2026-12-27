#!/usr/bin/env bash
# Whether a GPU's memory goes back between solves on a real NVIDIA card (results/gpu_memory_2026-12-26), run INSIDE the container by
# scripts/gpu-cloud/runpod.sh (`run --script`): the memory tests on CUDA and on Vulkan, then theta tune's two FGS classes that ran out of a 24 GB card's memory
# (6 players to depth 3, 9 to depth 2; BB ante of 1 bb, posted first, from the stack). Nothing else is timed.
#
#   nvidia_memory_session.sh             the pod
#   nvidia_memory_session.sh --rehearse  a machine without a card: the memory tests on software Vulkan, nothing installed or built for CUDA. OUT and CARGO_TARGET_DIR are the caller's.
#
# Launch (the coordinator, never from here; about 20 minutes, hard stop at 30): the mirror's commit has the code.
#   export THETA_POD_IMAGE=nvidia/cuda:12.8.1-base-ubuntu24.04 THETA_POD_DISK=80 THETA_CODE_MIRROR_PAIR=<this repository's commit>:<the mirror's>
#   scripts/gpu-cloud/runpod.sh run --gpu "NVIDIA GeForce RTX 4090" --cloud secure --minutes 30 --retries 1 --code --script scripts/gpu-cloud/nvidia_memory_session.sh --dry-run   (then --yes)
#
# After each step the results are packed again (/root/theta-bench/done names the archive for `runpod.sh fetch`). No key, nothing private.
set -uo pipefail
MODE=${1:-run}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
END=$(( $(date +%s) + ${THETA_BENCH_MINUTES:-30} * 60 ))
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never THETA_DEVICE_WARNINGS=off THETA_NO_UPDATE_CHECK=1 THETA_GPU_TEST=1 WGPU_BACKEND=vulkan
G=gpu-cubecl,gpu-cubecl-cuda RG=cubecl-cuda RUNTIMES="cuda wgpu" ROOT=/root
if [ "$MODE" = --rehearse ]; then
  G=gpu-cubecl RG=cubecl RUNTIMES=wgpu ROOT=${OUT:?OUT: a folder for the rehearsal}
  export THETA_GPU_FALLBACK=1 CARGO_TARGET_DIR=${CARGO_TARGET_DIR:?} CARGO_NET_OFFLINE=true
else
  export THETA_GPU_ADAPTER=nvidia CARGO_TARGET_DIR=/root/theta-target
fi
export ROOT
if [ "$MODE" = run ]; then OUT=/root/gpu_tests_$(date -u +%Y-%m-%dT%H%M)_$(nvidia-smi --query-gpu=name --format=csv,noheader | head -1 | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g'); fi
mkdir -p "$OUT/raw"
printf 'step\tseconds\tresult\n' > "$OUT/steps.tsv"

pack() {
  { cat "$OUT/machine.txt" 2>/dev/null; echo; cat "$OUT/steps.tsv"; } > "$OUT/summary.txt"
  [ "$MODE" = run ] || return 0
  mkdir -p /root/theta-bench
  local tgz; tgz=/root/$(basename "$OUT").tgz
  tar -C /root -czf "$tgz.part" "$(basename "$OUT")" && mv "$tgz.part" "$tgz" && echo "$tgz" > /root/theta-bench/done
}
step() { # NAME LIMIT_SECONDS COMMAND...
  local name=$1 limit=$2 left=$((END - $(date +%s))) t0 rc; shift 2
  [ "$left" -lt 20 ] && { printf '%s\t0\tskipped: no time\n' "$name" >> "$OUT/steps.tsv"; pack; return; }
  [ "$limit" -gt "$left" ] && limit=$left
  t0=$(date +%s); echo "[memory $(date -u +%H:%M:%S)] $name (at most $limit s)"
  timeout -k 10 "$limit" "$@" > "$OUT/raw/$name.txt" 2>&1; rc=$?
  printf '%s\t%s\t%s\n' "$name" $(($(date +%s) - t0)) "$([ $rc = 0 ] && echo ok || echo "FAILED ($rc)")" >> "$OUT/steps.tsv"
  grep -aE "^test |^test result|panicked|^error|Held|preflop.fgs/" "$OUT/raw/$name.txt" | cut -c1-600 | head -30
  pack
}
packages() {
  apt-get update -qq && apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils \
    libvulkan1 zlib1g-dev libzstd-dev libxml2-dev > /dev/null && curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0
}
# A filter that names no test is a failure: cargo says ok to it.
t() { # RUNTIME PACKAGE FEATURES FILTER [--ignored]
  local rt=$1 p=$2 f=$3; shift 3
  THETA_CUBECL_RUNTIME=$rt cargo test --profile fast-test --locked -p "$p" --features "$f" --lib -- "$@" --nocapture --test-threads 1 | tee "$ROOT/t.out"
  local rc=${PIPESTATUS[0]}
  [ "$rc" = 0 ] && grep -qE '^test result: ok\. [1-9]' "$ROOT/t.out"
}
export -f packages t

cd "$THETA" || exit 1
if [ "$MODE" = run ]; then
  step packages 300 bash -c packages
  . "$HOME/.cargo/env"
  # (A container has the compute part of the driver only.)
  step vulkan_driver 300 bash scripts/gpu-cloud/nvidia_vulkan.sh "$OUT/raw"
fi
{ echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"; echo "mirror_commit: $(git rev-parse HEAD 2>/dev/null)"; nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader; nproc; rustc --version; } > "$OUT/machine.txt"
# (One build after the other: each unpacks the same LLVM.)
[ "$MODE" = --rehearse ] || step fgs_race 900 bash -c "t cuda theta-api $G the_dear_classes_have_gpu_times --ignored"
for rt in $RUNTIMES; do
  step "store_$rt" 400 bash -c "t $rt theta-runtime $RG cubecl_memory"
  step "postflop_$rt" 600 bash -c "t $rt theta-postflop $G gpu_cubecl_solves_on_fresh_threads"
  step "fgs_$rt" 600 bash -c "t $rt theta-preflop $G solves_after_solves"
done
pack
[ "$MODE" = run ] || { cat "$OUT/steps.tsv"; exit 0; }
tgz=$(cat /root/theta-bench/done)
cat "$OUT/summary.txt"
echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
base64 -w 1000 "$tgz"
echo "=====THETA-RESULTS-END====="
sleep $((${THETA_IDLE_MINUTES:-10} * 60))
