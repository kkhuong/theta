#!/bin/bash
# One group of theta-postflop's GPU tests in CI, for the lavapipe jobs (gpu.yml; results/vulkan_windows_2026-12-25). As
# `cargo test ... -- FILTERS --nocapture --test-threads 1`, and:
# - a run in which no test passed fails (a filter that matches nothing is "ok" to cargo);
# - after a crash (a process that ended without "test result:") each test of the group runs again in a process of its own, with its
#   time and how it ended: one run then names every test that crashes, not only the first.
#
#   scripts/ci-gpu-tests.sh CARGO_ARGS... -- FILTERS...
#
# THETA_TEST_PACKAGE (theta-postflop): the crate. THETA_ALONE_SECONDS (240): the most one test may take in that second round.
set -uo pipefail
cargo_args=()
while [ $# -gt 0 ] && [ "$1" != -- ]; do cargo_args+=("$1"); shift; done
[ $# -gt 1 ] || { sed -n '2,/^set /p' "$0" | grep '^#'; exit 2; }
shift
pkg=${THETA_TEST_PACKAGE:-theta-postflop}
tests() { cargo test --profile fast-test --locked -p "$pkg" "${cargo_args[@]}" -- "$@"; }
log=$(mktemp)
t0=$SECONDS
tests "$@" --nocapture --test-threads 1 2>&1 | tee "$log"
rc=${PIPESTATUS[0]}
passed=$(sed -n 's/^test result: [a-zA-Z]*\. \([0-9]*\) passed.*/\1/p' "$log" | awk '{ n += $1 } END { print n + 0 }')
echo "GROUP exit $rc, $passed passed, $((SECONDS - t0)) s: $*"
if [ "$rc" = 0 ]; then
  [ "$passed" -gt 0 ] || { echo "no test passed: do the filters match?" >&2; exit 1; }
  exit 0
fi
# Failed tests say why above; a build that failed ran nothing.
if grep -q '^test result:' "$log" || ! grep -qE '^running [0-9]+ test' "$log"; then exit "$rc"; fi

echo "== the process ended early: each test alone"
one=$(mktemp)
tests "$@" --list 2> /dev/null | tr -d '\r' | sed -n 's/: test$//p' | while IFS= read -r t; do
  s=$SECONDS
  timeout -k 5 "${THETA_ALONE_SECONDS:-240}" cargo test --profile fast-test --locked -p "$pkg" "${cargo_args[@]}" -- \
    --exact "$t" --nocapture --test-threads 1 > "$one" 2>&1 < /dev/null
  code=$?
  # `timeout` ends cargo; on Windows the test's own process would run on.
  if [ "$code" -ge 124 ] && command -v taskkill > /dev/null; then
    MSYS_NO_PATHCONV=1 taskkill /F /FI "IMAGENAME eq ${pkg//-/_}*" > /dev/null 2>&1
  fi
  case $code in 0) how=ok ;; 124 | 137) how="no answer" ;; *) how="FAILED" ;; esac
  grep -q '^test result: ok. 0 passed; 0 failed; 1 ignored' "$one" && how=ignored
  echo "ALONE $how $((SECONDS - s)) s $t $(grep -oE 'exit code: 0x[0-9a-fA-F]+[^)]*|signal: [^)]*' "$one" | head -1)"
  [ "$how" = ok ] || [ "$how" = ignored ] || tail -25 "$one" | sed 's/^/    /'
done
exit "$rc"
