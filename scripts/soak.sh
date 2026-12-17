#!/bin/bash
# The refactor's soak test (docs/REFACTOR_2026-12.md, phase 0 / phase 4): one process opens hundreds of
# small postflop solves (never closed), Play hands, line_stats sessions, VAULT model builds and flop reports
# through the API and samples its resident memory after every round (crates/theta-api/tests/soak.rs).
#
#   scripts/soak.sh [OUT_DIR] [ROUNDS]
#
# OUT_DIR (default results/soak_<date>) gets soak_rss.csv, soak_summary.txt and the run's log. Set
# SOAK_MAX_GROWTH_MB to fail when memory after closing the solves stays more than that above the reference
# (the memory after round min(ROUNDS / 6, 50), once every kind of work has run)
# (phase 4's gate; measured on "held" memory, after the allocator gave its free pages back). SOAK_OPEN_SOLVES_MB (default 32)
# is the open solves' budget during the run, so that idle solves spill to disk and come back. CARGO_TARGET_DIR is honoured (build in your own target-<name>). The phase-0 "before"
# numbers are in results/refactor_baseline_2026-12-16/soak/.
set -euo pipefail
HERE=$(cd "$(dirname "$0")/.." && pwd)
OUT=${1:-$HERE/results/soak_$(date +%Y-%m-%d)}
ROUNDS=${2:-300}
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
cd "$HERE"
SOAK_ROUNDS=$ROUNDS SOAK_OUT=$OUT cargo test --release -p theta-api --test soak -- --ignored --nocapture 2>&1 | tee "$OUT/soak.log"
cat "$OUT/soak_summary.txt"
