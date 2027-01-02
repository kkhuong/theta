#!/bin/bash
# Scenario tests of scripts/unsafe-checks.sh with a fake cargo. The AddressSanitizer suite: every test program of the workspace runs once, one group
# is linked at a time and deleted after it (all at once filled a hosted Mac's disk, 2027-01), and a failure in the middle fails the run.
# The Kani step on this machine's path (not CI), with a fake cargo-kani: the
# step must run at any hour. On 2026-12-22 it ran under `bench.sh lock --quiet`, which refuses outside the night
# timing window (exit 4), so a daytime train's every harness failed "not run". Here the window is set to exclude the
# current hour, the benchmark lock is a scratch folder, and the fake `cargo kani` reports every harness it is given
# as proved. A few seconds; runs in CI's lint job. Exit 0 when every check passes.
#   scripts/test-unsafe-checks.sh
set -u
THETA=$(cd "$(dirname "$0")/.." && pwd)
S=$(mktemp -d "${TMPDIR:-/tmp}/unsafe-checks-test.XXXXXX")
mkdir -p "$S/bin" "$S/home/.kani"
cat > "$S/bin/cargo" <<'EOT'
#!/bin/bash
# Fake `cargo kani ...`: each `--harness PATH` proved, in Kani's terse `-j` output.
[ "$1" != metadata ] || exec "$REAL_CARGO" "$@"
if [ "${1:-} ${2:-}" = "+nightly build" ]; then exit 0; fi
if [ "${1:-} ${2:-}" = "+nightly test" ]; then
  # A program per test file, as cargo says it; how many lie there at once; one fails.
  mkdir -p "$CARGO_TARGET_DIR/out"; code=0
  while [ $# -gt 0 ] && [ "$1" != -- ]; do
    case $1 in
      --test) what="tests/$2.rs"; name=$2; shift ;;
      --lib|--bins|--doc) what="unittests src$1.rs"; name=$1 ;;
      *) shift; continue ;;
    esac
    shift
    echo "$name" >> "$FAKE_LOG"
    [ "$name" = --doc ] && continue
    : > "$CARGO_TARGET_DIR/out/$name-1"
    echo "     Running $what ($CARGO_TARGET_DIR/out/$name-1)" >&2
    [ "$name" != "${FAKE_FAILS:-}" ] || code=101
  done
  ls "$CARGO_TARGET_DIR/out" | wc -l >> "$FAKE_LOG.linked"
  exit $code
fi
[ "${1:-}" = kani ] || { echo "fake cargo: only kani, and nightly's build and test" >&2; exit 2; }
echo "$*" >> "$FAKE_LOG"
prev=; n=0
for a in "$@"; do
  if [ "$prev" = --harness ]; then
    n=$((n + 1))
    echo "Thread $n: Checking harness $a..."; echo "Thread $n:"; echo "VERIFICATION:- SUCCESSFUL"; echo "Verification Time: 0.1s"
  fi
  prev=$a
done
EOT
printf '#!/bin/bash\nexit 0\n' > "$S/bin/cargo-kani"
chmod +x "$S/bin/cargo" "$S/bin/cargo-kani"
h=$((10#$(date +%H)))
fail=0
check() { if eval "$2"; then echo "  ok   $1"; else echo "  FAIL $1"; fail=1; fi; }

echo "== The AddressSanitizer suite in groups"
suite() { # log, the test file that fails
  ( cd "$THETA" && env REAL_CARGO="$(command -v cargo)" PATH="$S/bin:$PATH" FAKE_LOG="$S/$1" FAKE_FAILS="$2" ASAN_GROUP=10 CARGO_TARGET_DIR="$S/target" TMPDIR="$S" \
      bash scripts/unsafe-checks.sh --asan-suite ) > "$S/$1.txt" 2>&1
}
files=$(cd "$THETA" && cargo metadata --no-deps --format-version 1 --locked | node -e '
  const all = JSON.parse(require("fs").readFileSync(0, "utf8")).packages.filter((p) => p.name !== "theta-check").flatMap((p) => p.targets);
  console.log([...new Set(all.filter((t) => t.test && t.kind.includes("test")).map((t) => t.name)), "--lib", "--bins", "--doc"].join("\n"));' | LC_ALL=C sort)
suite asan.log ""; code=$?
check "exit 0" "[ $code = 0 ]"
check "every test file, the unit tests and the doctests, each once" '[ -n "$files" ] && [ "$files" = "$(LC_ALL=C sort "$S/asan.log")" ]'
check "one group linked at a time (at most 10)" '[ "$(sort -n "$S/asan.log.linked" | tail -1)" = 10 ]'
check "and deleted after it" '[ -z "$(ls "$S/target/asan/out")" ]'
suite asan-fails.log "$(grep -v -- -- <<< "$files" | sed -n 15p)"; code=$?
check "a test that fails in one group fails the run, and the others still run" '[ $code = 1 ] && [ "$(grep -c "^FAIL  asan suite" "$S/asan-fails.log.txt")" = 1 ] && [ "$files" = "$(LC_ALL=C sort "$S/asan-fails.log")" ]'

echo "== Kani outside the night timing window (BENCH_WINDOW $(((h + 1) % 24))-$(((h + 2) % 24)), now ${h}h)"
( cd "$THETA" && env -u CI RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" HOME="$S/home" PATH="$S/bin:$PATH" FAKE_LOG="$S/cargo.log" BENCH_LOCK="$S/lock" \
    BENCH_WINDOW="$(((h + 1) % 24))-$(((h + 2) % 24))" CARGO_TARGET_DIR="$S/target" TMPDIR="$S" \
    bash scripts/unsafe-checks.sh --kani-harness sweep_add_stays_in_bounds --kani-harness arena_row_stays_in_its_block ) \
  > "$S/out.txt" 2>&1
echo "rc=$?" >> "$S/out.txt"
check "exit 0" "grep -qx 'rc=0' $S/out.txt"
check "cargo kani ran once per crate (1 call) with both harnesses" "[ -f $S/cargo.log ] && [ \$(wc -l < $S/cargo.log) = 1 ] && grep -q 'sweep_add_stays_in_bounds' $S/cargo.log && grep -q 'arena_row_stays_in_its_block' $S/cargo.log"
check "both reported PASS" "grep -q '^PASS  kani sweep_add_stays_in_bounds' $S/out.txt && grep -q '^PASS  kani arena_row_stays_in_its_block' $S/out.txt"
check "no window refusal" "! grep -q 'night window' $S/out.txt"
check "the benchmark lock released" "[ ! -e $S/lock ]"
[ $fail = 0 ] || { echo "output:"; cat "$S/out.txt"; }
echo "logs: $S"
exit $fail
