#!/bin/sh
# Apply each mutation patch locally, run the reference checks, record whether they FAIL (they must), restore the tree.
# Usage: results/reference_solver_2026-12-23/mutations/run.sh [patch ...]   (from the theta/ folder; never commits)
set -u
cd "$(dirname "$0")/../../.."
M=results/reference_solver_2026-12-23/mutations
for p in ${@:-$M/*.patch}; do
  git apply "$p" || { echo "$p: does not apply"; continue; }
  if cargo test -p theta-postflop --profile fast-test --lib --features reference reference:: 2>&1 | tee /tmp/mut.log | grep -q "^test result: FAILED"; then
    echo "$(basename $p): CAUGHT ($(grep -E '^test .* FAILED' /tmp/mut.log | sed 's/test reference::tests:://; s/ \.\.\. FAILED//' | tr '\n' ' '))"
  else
    echo "$(basename $p): NOT CAUGHT by the CI-sized tests"
  fi
  git checkout -- crates
done
