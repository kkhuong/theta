#!/usr/bin/env bash
# The whole test suite on this Mac (Apple silicon, e.g. the M3 Pro: 11 cores, 18 GB), in place of a cloud pod: nextest's
# `mac` profile (.config/nextest.toml: more tests at once than fast-test, the memory-heavy tests in a group that never
# runs more than two at once, the tests that use every core alone in theirs), the doctests after it, and the times.
#
#   scripts/test-mac.sh [--no-doc] [--threads N] [-- extra nextest args]
#
#   --no-doc       skip the doctests (cargo test --doc; nextest does not run them)
#   --threads N    tests at once (default: the profile's; THETA_TEST_THREADS also sets it)
#   after --        passed to nextest, e.g. `-- -p theta-api` or `-- -E 'test(golden)'`
#
# Builds with the fast-test cargo profile (release optimisation, debug assertions) into CARGO_TARGET_DIR (or target/).
# Waits first while a timing run holds the benchmark lock (scripts/bench.sh wait), as test-affected.sh does. On a Mac
# shared with other agents, run it under the gate: `bash <gate.sh> scripts/test-mac.sh`. Prints the build, nextest and
# doctest times, the total, and the 15 slowest tests (nextest's JUnit report). Exit status: non-zero when any step
# failed (every step runs regardless).
set -uo pipefail

doc=1; threads=${THETA_TEST_THREADS:-}; extra=()
while [ $# -gt 0 ]; do
  case "$1" in
    --no-doc) doc=0; shift ;;
    --threads) threads=$2; shift 2 ;;
    --) shift; extra=("$@"); break ;;
    -h|--help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "test-mac.sh: unknown argument $1 (see --help)" >&2; exit 2 ;;
  esac
done
THETA=$(cd "$(dirname "$0")/.." && pwd)
cd "$THETA"
target=${CARGO_TARGET_DIR:-$THETA/target}

"$THETA/scripts/bench.sh" wait || true
bash "$THETA/scripts/check-nextest-groups.sh" || exit 1   # a group filter naming no test would match nothing
nx=(cargo nextest run --profile mac --cargo-profile fast-test --workspace)
run=(--no-fail-fast)   # nextest refuses --no-fail-fast with --no-run
[ -n "$threads" ] && run+=(--test-threads "$threads")

now() { date +%s; }
t0=$(now)
"${nx[@]}" --no-run ${extra[@]+"${extra[@]}"}; build=$?
t1=$(now)
started=$(mktemp "${TMPDIR:-/tmp}/test-mac.XXXXXX"); trap 'rm -f "$started"' EXIT
status=$build
if [ $build = 0 ]; then
  "${nx[@]}" "${run[@]}" ${extra[@]+"${extra[@]}"}; status=$?
fi
t2=$(now)
docs=skipped
if [ $doc = 1 ] && [ ${#extra[@]} = 0 ]; then
  cargo test --profile fast-test --doc --workspace -q; d=$?
  docs="$(( $(now) - t2 )) s"
  [ $d != 0 ] && { docs="$docs (failed)"; [ $status = 0 ] && status=$d; }
fi
t3=$(now)

# nextest's store folder: the checkout's target/ (where the earlier runs' reports are), else CARGO_TARGET_DIR's
junit="$THETA/target/nextest/mac/junit.xml"
[ -f "$junit" ] || junit="$target/nextest/mac/junit.xml"
if [ -f "$junit" ] && [ "$junit" -nt "$started" ]; then
  echo "slowest tests (s):"
  # <testcase name="..." classname="package::binary" timestamp="..." time="12.345"/>, one per test
  grep -o '<testcase name="[^"]*" classname="[^"]*"[^>]* time="[0-9.]*"' "$junit" \
    | sed 's/<testcase name="\([^"]*\)" classname="\([^"]*\)".* time="\([0-9.]*\)"/\3 \2 \1/' \
    | sort -rn | head -15 | awk '{printf "  %8.1f  %s %s\n", $1, $2, $3}'
fi
echo "test-mac: build $((t1 - t0)) s, nextest $((t2 - t1)) s, doctests $docs; total $((t3 - t0)) s ($(( (t3 - t0) / 60 )) min $(( (t3 - t0) % 60 )) s); exit $status"
exit $status
