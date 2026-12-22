#!/bin/bash
# The CubeCL CI step (gpu.yml, linux-lavapipe) on a CPU pod: Ubuntu 24.04's Mesa lavapipe, all spots, then small ones.
O=/root/out; mkdir -p $O; exec > $O/session.log 2>&1
export DEBIAN_FRONTEND=noninteractive HOME=/root THETA_COMPAT=hrc THETA_GPU_TEST=1 WGPU_BACKEND=vulkan RUST_BACKTRACE=1 CARGO_INCREMENTAL=0
apt-get install -y -qq --no-install-recommends mesa-vulkan-drivers libvulkan1 vulkan-tools build-essential pkg-config libfontconfig1-dev >/dev/null
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null
. /root/.cargo/env; vulkaninfo --summary > $O/vulkaninfo.txt 2>&1
cd /opt/theta; T="cargo test --profile fast-test --locked -p theta-postflop --features gpu-cubecl --lib"
$T --no-run > $O/build.txt 2>&1; echo "build_exit: $?"
F="gpu_cubecl gpu_kernel gpu_lock_tests gpu_check --nocapture --test-threads 1"
s=$(date +%s); $T -- $F > $O/tests_all_spots.txt 2>&1; echo "all_spots_exit: $? seconds: $(( $(date +%s) - s ))"
s=$(date +%s); THETA_GPU_TEST_SPOTS=small $T -- $F > $O/tests_small_spots.txt 2>&1; echo "small_spots_exit: $? seconds: $(( $(date +%s) - s ))"
echo JOB-DONE
