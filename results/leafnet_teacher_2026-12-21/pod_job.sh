#!/bin/bash
# In the CPU pod (runpod.sh launch --cpu --ssh --code puts the checkout at /opt/theta): installs Rust, builds the two
# generators, checks one spot against its label from the earlier runs, then solve.sh on every vCPU. Started over ssh
# under nohup; STOP_AT (unix seconds) is the last start of a spot. Results: /root/out, read back with rsync.
set -u
export DEBIAN_FRONTEND=noninteractive OUT=/root/out; mkdir -p $OUT
say() { echo "=== $(date -u +%H:%M:%S) $*"; }
say setup
apt-get update -qq && apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git rsync >/dev/null || exit 1
curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1; . "$HOME/.cargo/env"
cd /opt/theta || exit 1
{ nproc; lscpu | grep -E "Model name|^CPU\(s\)|Thread"; free -g | head -2; rustc --version; } > $OUT/machine.txt
say build
cargo build --release -p theta-api --example leafnet_data --example leafnet_icm_eval 2>&1 | grep -E "^error|Finished" || exit 1
export BIN=/opt/theta/target/release/examples LEAFNET_MIN_DISK_GB=2
say check
THETA_STOCHASTIC_ROUNDING=0 LEAFNET_ICM=1 THETA_THREADS=1 LEAFNET_OFFSET=2000112 $BIN/leafnet_data $OUT/check.jsonl 1 2>&1 | tail -2
say solves
P=${P:-$(nproc)} bash results/leafnet_teacher_2026-12-21/solve.sh
say finished
