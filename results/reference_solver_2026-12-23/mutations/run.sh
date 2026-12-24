#!/bin/sh
# Apply each mutation patch locally, run the reference checks (the CI-sized tests), say whether they FAIL (they must), and
# reverse the patch (other uncommitted work in crates/ is left alone). Never commits. From the theta/ folder:  results/reference_solver_2026-12-23/mutations/run.sh [patch ...]
set -u
cd "$(dirname "$0")/../../.."
M=results/reference_solver_2026-12-23/mutations
LOG=$(mktemp)
for p in ${@:-$M/*.patch}; do
  git apply "$p" || { echo "$(basename $p): does not apply"; continue; }
  cargo test -p theta-postflop --profile fast-test --lib --features reference reference:: > "$LOG" 2>&1
  failed=$(grep -E '^test reference::.* FAILED$' "$LOG" | sed 's/^test reference::tests:://; s/ \.\.\. FAILED$//' | tr '\n' ' ')
  if ! grep -q '^test result' "$LOG"; then echo "$(basename $p): DID NOT BUILD OR RUN: $(grep -m1 '^error' "$LOG")"; elif [ -n "$failed" ]; then echo "$(basename $p): CAUGHT by: $failed"; else echo "$(basename $p): NOT CAUGHT by the CI-sized tests"; fi
  git apply -R "$p" || { echo "$(basename $p): could not be reverted; stopping"; exit 1; }
done
