#!/bin/bash
# Run inside a pod launched with runpod.sh launch --ssh --commit FULL_ID (rsync this in or it is in the checkout). CUDA checks
mkdir -p /root/out/raw
cd /opt/theta || exit 1
bash scripts/gpu-cloud/gpu3way_session.sh setup || exit 1
. $HOME/.cargo/env
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target THETA_CUBECL_RUNTIME=cuda
F="-p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --lib"
nvidia-smi -L > /root/out/machine.txt
cargo test --release --locked $F -- --include-ignored --nocapture --test-threads 1 df_accept > /root/out/raw/accept_split.txt 2>&1; echo "accept_split: $?" >> /root/out/machine.txt
THETA_GPU_SUMS=f32 cargo test --release --locked $F -- --ignored --nocapture --test-threads 1 df_interior > /root/out/raw/accept_f32.txt 2>&1; echo "accept_f32: $?" >> /root/out/machine.txt
cargo test --release --locked $F -- --nocapture --test-threads 1 gpu3_ gpu_df gpu_cubecl > /root/out/raw/tests_cuda.txt 2>&1; echo "tests_cuda: $?" >> /root/out/machine.txt
echo JOB-DONE >> /root/out/machine.txt
