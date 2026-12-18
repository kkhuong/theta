#!/usr/bin/env bash
# Merge a finished theta branch into main and run every gate in one go.
#
#   scripts/integrate.sh BRANCH [--push] [--skip-check]
#   scripts/integrate.sh --gates-only [--push] [--skip-check]   (after fixing a failed gate on top of the merge)
#   scripts/integrate.sh --run -- CMD ...   (any other commit/push in ~/Code, e.g. a results-only commit: runs CMD
#                                            in ~/Code under the integrate lock)
#
# Only one integrate runs at a time: the lock is ~/Code/.integrate_lock (waits while held; a dead owner's lock is
# taken over), and nothing starts while a merge is unresolved (MERGE_HEAD). Never commit or push in ~/Code by
# hand while a run holds the lock: use --run.
#
# Run it in the main checkout (~/Code, on main). Steps, stopping at the first failure:
#   1. theta/ has no uncommitted tracked changes (other projects' files are left alone);
#   2. git merge --no-ff BRANCH ("theta: merge BRANCH"); a conflict stops here for a person to resolve;
#   3. waits while the shared benchmark lock is held (someone is timing), then builds and runs the full suite:
#      cargo nextest (fast-test) and the doctests, in main's own build folder (scripts/slot.sh target main);
#   4. scripts/slot.sh verify main (no test binary built against another checkout's path);
#   5. theta-check river_polar river_srp turn_srp (fast-test build), scripts/check-docs.sh,
#      scripts/app-smoke.sh (headless: starts theta-website, loads the app page and a few API calls, stops it; ~20 s),
#      scripts/check-arch.sh --strict (any architecture violation fails the gate; since refactor phase 6; group 8 is
#      the unsafe gate's static check, safety/unsafe_sites.toml);
#   6. the unsafe gate's heavy checks when the merge touches a module with `unsafe` sites: Miri,
#      AddressSanitizer and Kani on those modules (scripts/unsafe-checks.sh --changed; needs nightly with Miri; Kani
#      only for the light harnesses of those modules, each under a KANI_TIMEOUT (20 min) and the benchmark lock, and
#      skipped with a notice where ~/.kani is missing; the heavy harnesses run by hand with --kani-heavy);
#   7. with --push: git push origin main.
# A failed gate leaves the merge commit on local main, unpushed: fix on top and run the gates again with
# `scripts/integrate.sh --gates-only [--push]`, or drop the merge with `git reset --hard ORIG_HEAD`.
# --skip-check skips theta-check (it needs network the first time to fetch postflop-solver).
# The log goes to $TMPDIR/theta-integrate-<time>.log; the summary is printed.
set -euo pipefail

CODE=/Users/kkhuong/Code
THETA=$CODE/theta
LOCK=${BENCH_LOCK:-$CODE/.bench_lock}
ILOCK=$CODE/.integrate_lock
push=0; check=1; gates_only=0; branch=; run_cmd=()
while [ $# -gt 0 ]; do
  case "$1" in
    --push) push=1 ;; --skip-check) check=0 ;; --gates-only) gates_only=1 ;;
    --run) shift; [ "${1:-}" = -- ] && shift; run_cmd=("$@"); break ;;
    -*) echo "unknown option $1" >&2; exit 2 ;; *) branch=$1 ;;
  esac
  shift
done
[ $gates_only = 1 ] || [ -n "$branch" ] || [ ${#run_cmd[@]} -gt 0 ] || { sed -n '2,/^set /p' "$0" | grep '^#'; exit 2; }

# One integrate at a time in the shared main checkout (2026-12-17: overlapping runs pushed each other's merges
# before their gates finished). The lock is a directory; a lock whose owner process is gone is taken over.
take_integrate_lock() {
  local n=0
  while ! mkdir "$ILOCK" 2>/dev/null; do
    local pid; pid=$(cat "$ILOCK/pid" 2>/dev/null || echo)
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      echo "   integrate lock: owner $pid is gone; taking it over" >&2; rm -rf "$ILOCK"; continue
    fi
    [ $n = 0 ] && echo "   integrate lock held by $(cat "$ILOCK/owner" 2>/dev/null || echo '?'); waiting" >&2; n=1
    sleep 20
  done
  echo $$ >"$ILOCK/pid"; echo "$$ ${branch:-${run_cmd[*]:-gates-only}} $(date '+%F %T')" >"$ILOCK/owner"
  trap 'rm -rf "$ILOCK"' EXIT
}
take_integrate_lock

cd "$CODE"
[ ! -f "$CODE/.git/MERGE_HEAD" ] || { echo "a merge is in progress in $CODE (MERGE_HEAD): finish or abort it first" >&2; exit 1; }
if [ ${#run_cmd[@]} -gt 0 ]; then "${run_cmd[@]}"; exit $?; fi
[ "$(git branch --show-current)" = main ] || { echo "not on main in $CODE" >&2; exit 1; }
LOG=${TMPDIR:-/tmp}/theta-integrate-$(date +%Y%m%d-%H%M%S).log
export CARGO_TARGET_DIR=$("$THETA/scripts/slot.sh" target main)
summary=()
step() { echo "== $1" | tee -a "$LOG"; }
ok() { summary+=("PASS  $1"); echo "   pass: $1"; }
fail() { summary+=("FAIL  $1"); printf '%s\n' "${summary[@]}"; echo "log: $LOG" >&2; exit 1; }

if [ $gates_only = 0 ]; then
  step "clean tree"
  [ -z "$(git status --porcelain --untracked-files=no -- theta)" ] || fail "theta/ has uncommitted changes"
  step "merge $branch"
  git merge --no-ff "$branch" -m "theta: merge $branch" >>"$LOG" 2>&1 \
    || { git status --short | grep -E '^(UU|AA|DU|UD)' >&2 || true; fail "merge $branch (conflicts above; resolve, commit, then --gates-only)"; }
  ok "merge $branch ($(git rev-parse --short HEAD))"
fi

wait_quiet() { local n=0; while [ -d "$LOCK" ]; do
  [ $n = 0 ] && echo "   benchmark lock held by $(cat "$LOCK/owner" 2>/dev/null || echo '?'); waiting"; n=1; sleep 30; done; }

cd "$THETA"
# Test runs left temp folders behind (one full run: ~0.5-1 GB; 33 GB had piled up by 2026-12-17). Since refactor
# phase 6 every test uses theta_runtime::tempdir::TempDir (theta-test-*, removed on drop and on a panic); this prune
# stays as a backstop (killed tests, older builds). Remove those older than six hours, so none in use by a running
# suite in another slot.
find "${TMPDIR:-/tmp}" -maxdepth 1 -mmin +360 \( -name 'theta-test-*' -o -name 'theta-*test*' -o -name 'theta-multiway-save*' \
  -o -name 'theta-native-api-*' -o -name 'theta-layout*' -o -name 'theta-iso*' -o -name 'theta_golden_*' \
  -o -name 'theta-integrate-*.log' -o -name 'pie-*tests*' -o -name 'pie_pio*' -o -name 'hrc_pio*' \) \
  -exec rm -rf {} + 2>/dev/null || true
step "suite (nextest, fast-test)"; wait_quiet
cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast >>"$LOG" 2>&1 \
  || fail "nextest ($(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//'))"
ok "nextest: $(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//')"
step "doctests"; wait_quiet
cargo test --profile fast-test --doc --workspace >>"$LOG" 2>&1 || fail "doctests"
ok "doctests"
step "stale paths"
scripts/slot.sh verify main >>"$LOG" 2>&1 || fail "slot verify main (scripts/slot.sh clean main, then --gates-only)"
ok "no other checkout's path in the build"
if [ $check = 1 ]; then
  step "theta-check"; wait_quiet
  cargo run --profile fast-test -q -p theta-check --bin theta-check -- river_polar river_srp turn_srp >>"$LOG" 2>&1 || fail "theta-check"
  ok "theta-check river_polar river_srp turn_srp"
fi
step "check-docs"
scripts/check-docs.sh "$CARGO_TARGET_DIR/fast-test/theta" >>"$LOG" 2>&1 || fail "check-docs"
ok "check-docs"
step "app smoke"
scripts/app-smoke.sh >>"$LOG" 2>&1 || fail "app smoke (see the log: scripts/app-smoke.sh)"
ok "app smoke (server, app page, API calls)"
step "check-arch (strict)"
arch_rc=0; arch_out=$(scripts/check-arch.sh --strict 2>&1) || arch_rc=$?
printf '%s\n' "$arch_out" >> "$LOG"
arch=$(printf '%s\n' "$arch_out" | grep "^arch violations" | sed "s/^arch violations: //")
if [ $arch_rc != 0 ]; then
  printf '%s\n' "$arch_out" | grep '^ *\[ \]' >&2 || true
  fail "check-arch --strict (${arch:-see log})"
fi
ok "check-arch: ${arch:-see log}"
step "unsafe heavy checks"
umods=$(snake scripts/check_unsafe.py modules --base origin/main)
if [ -n "$umods" ]; then
  wait_quiet
  scripts/unsafe-checks.sh --changed origin/main >>"$LOG" 2>&1 || fail "unsafe heavy checks: Miri / ASan / Kani on $(echo $umods) (see log)"
  ok "unsafe heavy checks (Miri, ASan, Kani where installed): $(echo $umods)"
else
  ok "unsafe heavy checks: no module with unsafe sites changed"
fi

if [ $push = 1 ]; then
  step "push"; cd "$CODE"; git push origin main >>"$LOG" 2>&1 || fail "push"; ok "pushed $(git rev-parse --short HEAD)"
fi
printf '%s\n' "${summary[@]}"; echo "log: $LOG"
