#!/bin/bash
# The second RTX 3090 session of results/gpu_3way_cubecl_2026-12-21: CUDA only, in this order: tests, the live-hand
# split on against off, whole solves; then, if minutes are left, the tests with f32 sums.
mkdir -p /root/out/raw
cd /opt/theta || exit 1
J=scripts/gpu-cloud/gpu3way_session.sh
bash $J setup || exit 1
. $HOME/.cargo/env
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target THETA_CUBECL_RUNTIME=cuda
t() {
  THETA_GPU3_DF=$1 cargo test --release --locked -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --lib -- \
    gpu3_ gpu_df auto_needs --nocapture --test-threads 1 > /root/out/raw/tests_cuda_df$1.txt 2>&1
  echo "tests_cuda_df$1_exit: $?" | tee -a /root/out/machine.txt
}
t 1
bash $J split
bash $J solves
t 0
echo JOB-DONE
