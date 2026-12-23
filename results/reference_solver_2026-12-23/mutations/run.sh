#!/bin/sh
# Apply each mutation patch locally, run the reference checks (the CI-sized tests), say whether they FAIL (they must), and
# restore the tree. Never commits. From the theta/ folder:  results/reference_solver_2026-12-23/mutations/run.sh [patch ...]
set -u
cd "$(dirname "$0")/../../.."
M=results/reference_solver_2026-12-23/mutations
for p in ${@:-$M/*.patch}; do
  git apply "$p" || { echo "$(basename $p): does not apply"; continue; }
  cargo test -p theta-postflop --profile fast-test --lib --features reference reference:: > /tmp/mut.log 2>&1
  failed=$(grep -E '^test reference::.* FAILED$' /tmp/mut.log | sed 's/^test reference::tests:://; s/ \.\.\. FAILED$//' | tr '\n' ' ')
  if [ -n "$failed" ]; then echo "$(basename $p): CAUGHT by: $failed"; else echo "$(basename $p): NOT CAUGHT by the CI-sized tests"; fi
  git checkout -- crates
done
