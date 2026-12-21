#!/bin/bash
# The exhaustive evaluator equivalence of refactor phase 1 (docs/REFACTOR_2026-12.md): all 2,598,960 five-card,
# 20,358,520 six-card and 133,784,560 seven-card hands through theta-cards' evaluator and every evaluator theta
# had before (frozen copies in crates/theta-cards/tests/eval_exhaustive.rs). The normal test suite runs a
# sample of 300,000 hands of each size. It also times each evaluator on one thread (`speed_of_each_evaluator`).
#
#   scripts/eval-exhaustive.sh            (release build; uses every core)
#
# The run is timed, so it takes the shared benchmark lock (as scripts/bench.sh, /Users/kkhuong/Code/.bench_lock or
# $BENCH_LOCK) after building, and releases it when done.
set -eu
HERE=$(cd "$(dirname "$0")/.." && pwd)
LOCK=${BENCH_LOCK:-/Users/kkhuong/Code/.bench_lock}
cd "$HERE"
cargo test --release -p theta-cards --test eval_exhaustive --no-run
while ! mkdir "$LOCK" 2>/dev/null; do
  echo "waiting for the benchmark lock $LOCK" >&2
  sleep 30
done
echo "eval-exhaustive $$" > "$LOCK/owner"
trap 'rm -rf "$LOCK"' EXIT
cargo test --release -p theta-cards --test eval_exhaustive -- --ignored --nocapture --test-threads 1
