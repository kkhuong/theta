#!/bin/bash
# In the pod: compile the tip's feature sets and run the CubeCL tests, then the goldens and the docs gate.
set -uo pipefail
OUT=/root/out; mkdir -p $OUT; exec > $OUT/verify.log 2>&1
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/tgt THETA_GPU_TEST=1
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils libvulkan1 zlib1g-dev libzstd-dev libxml2-dev >/dev/null
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1; . $HOME/.cargo/env
cd /opt/theta; nproc; rustc --version
F="--profile fast-test --locked"
step() { local n=$1; shift; "$@" > $OUT/$n.txt 2>&1; echo "STEP $n exit $?"; grep -E "^test result|^error|FAILED|panicked" $OUT/$n.txt | head -12; }
step cuda cargo test $F -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --lib -- gpu_cubecl_cuda --nocapture --test-threads 1
step check cargo test $F -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --lib -- gpu_check gpu_lock_tests gpu_kernel --nocapture --test-threads 1
step golden cargo test $F -p theta-api -p theta-cli --no-fail-fast --test reference --test golden_api --test golden_cli
step wgpu_compile cargo test $F -p theta-postflop --features gpu-wgpu --lib --no-run
echo ALL-DONE
