#!/bin/bash
# Re-measure of the gate table after the merge onto main (2026-12-19): the same cases, iterations and harness as
# gate1 (../bench.sh: medians of REPS processes, CPU + breadth-first in one process, subtree alone in another, the
# order alternating), on the merged code's gpu_bench.
#   scripts/bench.sh lock --quiet -- results/gpu_subtree_2026-12-18/merge/run.sh GPU_BENCH_BIN OUT_DIR [REPS]
# Build: cargo build --release -p theta-postflop --features gpu --example gpu_bench
# No ante: every spot starts postflop, the pot dead money at the root (1000 chips; river_polar 100).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
exec "$here/../bench.sh" "$1" "$2" "${3:-3}" "river_polar:4000:plain:f32 river:1000:plain:f32 river_big:300:plain:f32 river_wide:300:plain:f32 turn:30:plain:f32 river:400:icm:f32 turn:30:icm:f32 river:1000:plain:li turn:30:plain:li"
