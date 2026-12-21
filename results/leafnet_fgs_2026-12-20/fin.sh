#!/bin/bash
# The branch's gate on a Runpod CPU pod (the Mac's benchmark lock was busy): regenerates docs/operations.md and the
# goldens the change moves (CLI ops_json: the schema's new text; API nash_leafnet_icm: the ICM net's tables are no
# longer forced to zero-sum, and the tournament net when one ships), runs the whole workspace's tests, and copies the
# regenerated files to OUT/regen for the branch. From the checkout, OUT set.
set -x
. "$HOME/.cargo/env"
cargo build --release -p theta-cli 2>&1 | grep -E "^error|-->|Finished"
target/release/theta ops --markdown > docs/operations.md
GOLDEN_UPDATE=1 GOLDEN_FILTER=ops_json cargo test --release -p theta-cli --test golden_cli 2>&1 | grep -E "test result|FAILED|panicked"
GOLDEN_UPDATE=1 GOLDEN_FILTER=nash_leafnet_icm cargo test --release -p theta-api --test golden_api 2>&1 | grep -E "test result|FAILED|panicked"
mkdir -p $OUT/regen
git status --short > $OUT/regen/status.txt
for f in $(git status --short | awk '{print $2}' | grep -E "^(docs|crates)/"); do mkdir -p $OUT/regen/$(dirname $f); cp $f $OUT/regen/$f; done
git diff --stat > $OUT/regen/diffstat.txt
t0=$(date +%s)
cargo test --release --workspace --no-fail-fast > $OUT/tests_full.log 2>&1
echo "workspace tests exit $? in $(( $(date +%s) - t0 )) s"
grep -E "^test result|FAILED|panicked|^error" $OUT/tests_full.log | sort | uniq -c | sort -rn | head -40 > $OUT/tests_summary.txt
cat $OUT/tests_summary.txt
