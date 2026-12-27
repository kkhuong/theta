#!/usr/bin/env bash
# Why exact bunching on CUDA leaves the CPU (results/cuda_bunching_2026-12-24), run INSIDE an NVIDIA container by
# scripts/gpu-cloud/runpod.sh: the failing test, the per-iteration trace (`bunching_trace_cuda`) with the decisions that part
# first, then the same with CubeCL's FMA contraction off (a copy of cubecl-llvm with one line changed). No ante: postflop.
set -uo pipefail
MINUTES=${THETA_BENCH_MINUTES:-40}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
END=$(( $(date +%s) + MINUTES * 60 ))
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
say() { echo "[bunching $(date -u +%H:%M:%S)] $*"; }

SLUG=$(nvidia-smi --query-gpu=name --format=csv,noheader | head -1 | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g')
OUT=/root/gpu_cubecl_cloud_$(date -u +%Y-%m-%dT%H%M)_$SLUG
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
FEATS=gpu-cubecl,gpu-cubecl-cuda
suite() { # NAME [cargo config...]: build the tests, run them
  local name=$1 t; shift
  cargo "$@" test --profile fast-test -p theta-postflop --features $FEATS --lib --no-run > /root/build_$name.log 2>&1 || { tail -30 /root/build_$name.log; return 1; }
  t=$(sed -n 's/.*Executable unittests src\/lib.rs (\(.*\))$/\1/p' /root/build_$name.log)
  [ "${t:0:1}" = / ] || t=$THETA/$t
  cp "$t" /root/test_$name
  say "runs $name"
  export THETA_GPU_TEST=1 THETA_CUBECL_RUNTIME=cuda
  (cd crates/theta-postflop
   timeout 200 /root/test_$name gpu_cubecl_cuda_bunching_matches --nocapture --test-threads 1 > "$OUT/raw/test_$name.txt" 2>&1
   DUMP=1 AT=1,2,3,4,5,6,7,8,9,10 NUDGES=2 STORAGES=li,f32 timeout 200 /root/test_$name bunching_trace_cuda --ignored --nocapture > "$OUT/raw/dump_$name.txt" 2>&1
   timeout 500 /root/test_$name bunching_trace_cuda --ignored --nocapture > "$OUT/raw/trace_$name.txt" 2>&1
   BUN=0 NUDGES=4 timeout 300 /root/test_$name bunching_trace_cuda --ignored --nocapture > "$OUT/raw/trace_nobunching_$name.txt" 2>&1)
}
suite fma
cp -r "$HOME"/.cargo/registry/src/*/cubecl-llvm-0.11.4 /root/cubecl-llvm
sed -i 's/LlvmTarget::Nvptx => FastmathFlagsAttr(FastmathFlags::CONTRACT)/LlvmTarget::Nvptx => FastmathFlagsAttr::default()/' /root/cubecl-llvm/src/shared/to_llvm/math.rs
grep -n "LlvmTarget::Nvptx =>" /root/cubecl-llvm/src/shared/to_llvm/math.rs
suite nofma --config 'patch.crates-io.cubecl-llvm.path="/root/cubecl-llvm"'
print_results
touch /root/session-ready
if [ "${THETA_BENCH_DEV:-0}" = 1 ]; then
  say "dev mode: up until /root/stop or the time limit"
  while [ ! -e /root/stop ] && [ "$(date +%s)" -lt "$END" ]; do sleep 5; done
  print_results
fi
say "done"
sleep $(( ${THETA_IDLE_MINUTES:-10} * 60 ))
