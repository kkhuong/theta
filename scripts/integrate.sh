#!/usr/bin/env bash
# Merge finished theta branches into main, run the gates once on the result, and push what passes.
#
#   scripts/integrate.sh --queue BRANCH [BRANCH...]   what agents use: append to ~/Code/.integrate_queue and wait;
#                                              whoever holds the lock next takes every queued branch into one train
#                                              (and pushes); prints this branch's outcome, exits 0 only if merged
#   scripts/integrate.sh --train B1 B2 ... [--push] [--skip-check] [--tier T]   merge B1, B2, ... in order, gate once
#   scripts/integrate.sh BRANCH [--push] [--skip-check] [--tier T]              a train of one
#   scripts/integrate.sh --gates-only [--push] [--skip-check] [--tier T]   gates on main as it is (after a fix on top)
#   scripts/integrate.sh --nightly [--skip-check]  the full gates (and every app smoke page) on main as it is, no
#                                              merge; records the result (below). For a nightly cron/launchd entry.
#   scripts/integrate.sh --run -- CMD ...      any other commit/push in ~/Code (a results-only commit): runs CMD in
#                                              ~/Code under the integrate lock
#   scripts/integrate.sh --drop-pending        take an unverified merge (~/Code/.integrate_pending) off local main,
#                                              keeping the commits made after it
#
# Unverified merges (2026-12-17: 178a971 failed its app smoke, stayed on local main, and a later `--run -- git push`
# pushed it): whenever a run ends with commits on local main that no gate passed (a failed --gates-only, main itself
# failing, a run killed mid-train), it writes ~/Code/.integrate_pending (the last verified commit, the unverified
# tip, the branches, the gate, the log). While that file exists, trains, queued runs and any `--run` command that
# pushes refuse to start; `--gates-only` is the way to fix it (fix on top, then `--gates-only --push`: a pass clears
# the file), or `--drop-pending` takes the unverified commits off local main (git reset --keep to the last verified
# commit, then the commits made after the failure merged or cherry-picked again; refused once they are pushed).
#
# Only one integrate runs at a time: the lock is ~/Code/.integrate_lock (waits while held; a dead owner's lock is
# taken over), and nothing starts while a merge is unresolved (MERGE_HEAD). Never commit or push in ~/Code by hand
# while a run holds the lock: use --run. A run with --push also takes every branch queued in ~/Code/.integrate_queue
# (after its own); each branch's outcome is appended to ~/Code/.integrate_done (time, branch, outcome, commit, log).
#
# The train (in the main checkout ~/Code, on main; theta/ must have no uncommitted tracked changes):
#   1. each branch in order: git merge --no-ff ("theta: merge BRANCH"); a conflict aborts that merge and skips that
#      branch only (outcome "conflict"); a branch with nothing new is "up to date";
#   2. the gates, once, on the result, at the tier of the whole diff (below);
#   3. a failed gate bisects: the train is cut to its first half (git reset --keep, which never touches other
#      projects' files) and gated again, halving until the first failing branch is found; that branch stays unmerged
#      (outcome "gate failed: GATE"), the branches after it are merged again on the passing prefix and gated again;
#   4. with --push: git push origin main of the passing result. The summary lists every branch's outcome.
#   5. after a push (here and in `--gates-only --push`): the public mirror (Kevin 2026-12-18; github.com/kkhuong/theta,
#      remote mirror-theta, free CI on every change): `git subtree split --prefix=theta`, scripts/secret-scan.sh on
#      the commits the mirror does not have yet, then git push mirror-theta SPLIT:main. Skipped at once when the
#      mirror's tree already equals theta/'s. A mirror failure leaves the merge as it is ("FAIL  mirror" in the
#      summary, exit code unchanged); the next push retries, since the split always holds all of theta's history.
# Fix a failed branch in its slot and queue it again. If two rounds blame their first branch for the same gate, the
# run gates main alone; when main itself fails it stops (fix main, then `--gates-only --push`).
#
# Tiers (Kevin 2026-12-17): the diff to be pushed (origin/main..result) picks the gates; the run prints the tier and
# the file that decided it. --tier full|full-local|web|docs overrides it.
#   docs  only *.md / *.tex / *.pdf / *.bib, docs/ (but docs/operations.md, which a test reads), results/ (but a
#         results folder the code reads, and the app's smoke pages), .github/, LICENSE / NOTICE, and the scripts no
#         gate runs (NO_GATE_SCRIPTS): check-arch --strict, check-docs, the stale-path check. No suite.
#   web   only crates/theta-server/web/** and results/gui_merge_2026-12-16/smoke/**, plus docs-tier files:
#         the docs gates, theta-website's own tests, the app smoke with every smoke page.
#   full  anything else (Rust, Cargo files, .config/, gate scripts, fixtures and goldens, safety/, version.txt).
#         Paths outside theta/ (other projects' commits on local main) do not count.
#         Since 2026-12-18 (Kevin: the public CI is the heavy gate, the Mac runs the fast ones): the exact commit goes
#         to the public CI first (scripts/ci-branch.sh: pushed to the mirror as ci/train-<sha>, every OS, sharded
#         suite, lint, theta-check, x86-v3), and meanwhile, here: check-arch, one fast-test build, check-docs, the
#         train's affected tests (scripts/test-affected.sh origin/main), the stale-path check, theta-check, the app
#         smoke and the unsafe gate's heavy checks; then the CI run must be green. CI unavailable (exit 3) or
#         INTEGRATE_CI=off: the whole suite here instead.
#   full-local  (--tier full-local; the nightly; the "is main itself bad" check) the full tier as before, on this Mac:
#         check-arch, one fast-test build, check-docs, the nextest suite with the doctests beside it, the stale-path
#         check, theta-check (river_polar river_srp turn_srp), the app smoke, and the unsafe gate's heavy checks
#         (Miri, ASan, Kani's light harnesses) when a module with unsafe sites changed.
# --nightly: the full tier with every smoke page; writes $TMPDIR/theta-nightly-<time>.log and ~/Code/.integrate_nightly
# (last_run, last_pass commit, log).
#
# Every cargo step waits while a timing run holds the benchmark lock (scripts/bench.sh wait: in the night window
# 22:00-08:00 any holder; by day only a BENCH_ANYTIME timing run). --skip-check skips theta-check (it needs network
# the first time to fetch postflop-solver). The log goes to $TMPDIR/theta-integrate-<time>.log.
# This script copies itself to a temporary file and runs from there, so a merge that changes it cannot change the
# running copy (bash reads a script while it runs).
set -euo pipefail

if [ -z "${THETA_INTEGRATE_COPY:-}" ]; then
  _copy=$(mktemp "${TMPDIR:-/tmp}/theta-integrate-self.XXXXXX")
  cp "$0" "$_copy"
  THETA_INTEGRATE_COPY=$_copy exec bash "$_copy" "$@"
fi
SELF_COPY=$THETA_INTEGRATE_COPY; unset THETA_INTEGRATE_COPY

CODE=${INTEGRATE_CODE:-/Users/kkhuong/Code}
THETA=$CODE/theta
ILOCK=$CODE/.integrate_lock
QUEUE=$CODE/.integrate_queue
DONE=$CODE/.integrate_done
NIGHTLY_FILE=$CODE/.integrate_nightly
PENDING=$CODE/.integrate_pending
SMOKE_DIR=results/gui_merge_2026-12-16/smoke
# Scripts that no gate, test or build runs: a change to them alone is docs-tier. Any other script is full-tier.
NO_GATE_SCRIPTS="bench.sh bench_util.py ship.sh soak.sh linux-test.sh build-native.sh build-native.ps1 cross-check.sh
eval-exhaustive.sh referee_par.sh referee_ranges.js referee_report.js compare_gtow.js gtow_fixtures.js secret-scan.sh
perf-ci.sh perf_ci.py perf_calib.rs"

push=0; check=1; mode=train; branches=(); run_cmd=(); force_tier=
usage() { sed -n '2,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --push) push=1 ;; --skip-check) check=0 ;; --gates-only) mode=gates ;; --nightly) mode=nightly ;;
    --train) ;; --queue) mode=queue; push=1 ;; --drop-pending) mode=drop ;;
    --tier) shift; force_tier=${1:-}; case "$force_tier" in full|full-local|web|docs) ;; *) echo "--tier full|full-local|web|docs" >&2; exit 2 ;; esac ;;
    --run) shift; [ "${1:-}" = -- ] && shift; run_cmd=("$@"); mode=run; break ;;
    -h|--help) usage ;;
    -*) echo "unknown option $1" >&2; exit 2 ;;
    *) branches+=("$1") ;;
  esac
  shift
done
case $mode in
  train|queue) [ ${#branches[@]} -gt 0 ] || usage ;;
  run) [ ${#run_cmd[@]} -gt 0 ] || usage ;;
esac

cleanup() { rm -f "$SELF_COPY"; [ "$(cat "$ILOCK/pid" 2>/dev/null)" != $$ ] || rm -rf "$ILOCK"; }
trap cleanup EXIT

# ------------------------------------------------------------------ the queue
if [ $mode = queue ]; then
  for b in "${branches[@]}"; do
    git -C "$CODE" rev-parse -q --verify "refs/heads/$b" >/dev/null || { echo "no branch $b" >&2; exit 2; }
    printf '%s\t%s\t%s\n' "$b" $$ "$(date '+%F %T')" >>"$QUEUE"
    echo "queued $b ($QUEUE); the next integrate run takes it. Waiting for the lock to learn the outcome."
  done
fi
# Takes every queued branch (atomically: the file is renamed first, so a branch queued meanwhile starts a new file).
drain_queue() {
  [ -f "$QUEUE" ] || return 0
  local tmp="$QUEUE.taking.$$"
  mv "$QUEUE" "$tmp" 2>/dev/null || return 0
  sleep 1   # an append that opened the file just before the rename lands in $tmp
  cut -f1 "$tmp"; rm -f "$tmp"
}

# ------------------------------------------------------------------ unverified merges
pending_get() { sed -n "s/^$1=//p" "$PENDING" 2>/dev/null | head -1; }
pending_refuse() { # WHAT: exits when an unverified merge is pending
  [ -f "$PENDING" ] || return 0
  echo "integrate: refusing $1: local main has an unverified merge (~/Code/.integrate_pending):" >&2
  sed 's/^/   /' "$PENDING" >&2
  echo "   fix it on top and run \`scripts/integrate.sh --gates-only --push\` (a pass clears it), or take it off local" >&2
  echo "   main with \`scripts/integrate.sh --drop-pending\`" >&2
  exit 3
}
pending_write() { # BASE TIP WHAT GATE
  # Only theta/ needs theta's gates: commits between BASE and TIP that change nothing under theta/ (another project's,
  # e.g. hiros-rs committed on local main and not pushed yet) are not unverified theta work (Kevin 2026-12-18).
  if git -C "$CODE" diff --quiet "$1" "$2" -- theta 2>/dev/null; then
    echo "   local main is past the last verified commit only outside theta/: nothing unverified for theta" >&2
    return 0
  fi
  printf 'base=%s\ncommit=%s\nbranches=%s\ngate=%s\nlog=%s\ntime=%s\n' "$1" "$2" "$3" "$4" "${LOG:-?}" "$(date '+%F %T')" >"$PENDING"
  echo "   unverified commits stay on local main: recorded in $PENDING (pushes refused until --gates-only passes or --drop-pending)" >&2
}

# ------------------------------------------------------------------ the lock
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
  echo $$ >"$ILOCK/pid"
  echo "$$ $mode ${branches[*]:-${run_cmd[*]:-}} $(date '+%F %T')" >"$ILOCK/owner"
}
take_integrate_lock

cd "$CODE"
[ ! -f "$CODE/.git/MERGE_HEAD" ] || { echo "a merge is in progress in $CODE (MERGE_HEAD): finish or abort it first" >&2; exit 1; }
if [ $mode = run ]; then
  case " ${run_cmd[*]} " in *push*) pending_refuse "a push (--run ${run_cmd[*]})" ;; esac
  "${run_cmd[@]}"; exit $?
fi
if [ $mode = drop ]; then
  [ -f "$PENDING" ] || { echo "nothing pending ($PENDING does not exist)"; exit 0; }
  base=$(pending_get base); tip=$(pending_get commit)
  [ "$(git branch --show-current)" = main ] || { echo "not on main in $CODE" >&2; exit 1; }
  git merge-base --is-ancestor "$tip" HEAD || { echo "the pending tip $tip is not on main any more; removing $PENDING"; rm -f "$PENDING"; exit 0; }
  if git merge-base --is-ancestor "$tip" origin/main; then
    echo "the unverified commits are already pushed (origin/main contains $tip): fix forward and run --gates-only --push" >&2; exit 1
  fi
  echo "dropping from local main (unverified, never pushed):"; git log --oneline --first-parent "$base..$tip" | sed 's/^/   /'
  later=$(git rev-list --reverse --first-parent "$tip..HEAD")
  [ -z "$later" ] || { echo "keeping the commits made after it (applied again):"; git log --oneline --first-parent "$tip..HEAD" | sed 's/^/   /'; }
  orig=$(git rev-parse HEAD)
  git reset -q --keep "$base" || { echo "git reset --keep $base refused (local changes in files it would touch); nothing changed" >&2; exit 1; }
  for c in $later; do
    if [ -n "$(git rev-parse -q --verify "$c^2" 2>/dev/null)" ]; then
      git merge -q --no-ff "$c^2" -m "$(git log -1 --format=%B "$c")" >/dev/null 2>&1 && continue
    else
      git cherry-pick --allow-empty "$c" >/dev/null 2>&1 && continue
    fi
    git merge --abort 2>/dev/null || git cherry-pick --abort 2>/dev/null || true
    git reset -q --keep "$orig" || true
    echo "could not apply $(git log -1 --oneline "$c") again; local main restored to $(git rev-parse --short "$orig")" >&2; exit 1
  done
  rm -f "$PENDING"
  echo "dropped: local main is $(git rev-parse --short HEAD) (was $(git rev-parse --short "$orig")); $PENDING removed"
  exit 0
fi
[ "$(git branch --show-current)" = main ] || { echo "not on main in $CODE" >&2; exit 1; }
if [ $mode = nightly ]; then
  LOG=${TMPDIR:-/tmp}/theta-nightly-$(date +%Y%m%d-%H%M%S).log
else
  LOG=${TMPDIR:-/tmp}/theta-integrate-$(date +%Y%m%d-%H%M%S).log
fi
export CARGO_TARGET_DIR=${INTEGRATE_TARGET:-$("$THETA/scripts/slot.sh" target main)}
FT=$CARGO_TARGET_DIR/fast-test
summary=()
note() { summary+=("$1"); echo "   $1"; }
step_t0=0
step() { step_t0=$SECONDS; echo "== $1" | tee -a "$LOG"; }
took() { echo "$((SECONDS - step_t0)) s"; }
wait_bench() { "$THETA/scripts/bench.sh" wait; }

# The public mirror (header, step 5). Runs after a successful push of main; never fails the run.
MIRROR=mirror-theta
mirror_push() {
  git -C "$CODE" remote get-url "$MIRROR" >/dev/null 2>&1 || { note "SKIP  mirror (no remote $MIRROR)"; return 0; }
  local have want split range
  git -C "$CODE" fetch -q "$MIRROR" main >>"$LOG" 2>&1 || true
  have=$(git -C "$CODE" rev-parse -q --verify "refs/remotes/$MIRROR/main^{tree}" 2>/dev/null || true)
  want=$(git -C "$CODE" rev-parse HEAD:theta)
  [ "$have" != "$want" ] || { note "PASS  mirror up to date"; return 0; }
  step "mirror"
  split=$(git -C "$CODE" subtree split -q --prefix=theta HEAD 2>>"$LOG") || { note "FAIL  mirror: subtree split ($(took))"; return 0; }
  range=$split
  git -C "$CODE" rev-parse -q --verify "refs/remotes/$MIRROR/main" >/dev/null && range="refs/remotes/$MIRROR/main..$split"
  if ! "$THETA/scripts/secret-scan.sh" "$range" >>"$LOG" 2>&1; then
    note "FAIL  mirror: scripts/secret-scan.sh found possible credentials ($range; kinds and files in $LOG); not published"
    return 0
  fi
  if git -C "$CODE" push -q "$MIRROR" "$split:refs/heads/main" >>"$LOG" 2>&1; then
    note "PASS  mirror kkhuong/theta = $(git -C "$CODE" rev-parse --short "$split") ($(took))"
  else
    note "FAIL  mirror: push to $MIRROR ($(took); log: $LOG)"
  fi
}

# ------------------------------------------------------------------ tiers
# classify BASE HEAD: sets TIER (docs < web < full) and TIER_WHY (the file that decided it).
classify() {
  local f p top t n=0
  TIER=docs; TIER_WHY="only docs, results and scripts no gate runs"
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    n=$((n + 1))
    case "$f" in theta/*) p=${f#theta/} ;; *) p= ;; esac
    case "$p" in
      "") n=$((n - 1)); continue ;;                         # another project's commit on main: not theta's gates
      docs/operations.md) t=full ;;                           # theta-api's reference test compares it
      "$SMOKE_DIR"/*|crates/theta-server/web/*) t=web ;;
      *.md|*.tex|*.pdf|*.bib) t=docs ;;
      results/*)
        top=${p#results/}; top=${top%%/*}
        if [ "$top" != "${p#results/}" ] && grep -rqF "results/$top" "$THETA/crates" --include='*.rs'; then t=full; else t=docs; fi ;;
      docs/*|.github/*|LICENSE|NOTICE) t=docs ;;
      scripts/*) case " $(echo $NO_GATE_SCRIPTS) " in *" ${p#scripts/} "*) t=docs ;; *) t=full ;; esac ;;
      *) t=full ;;
    esac
    case "$TIER:$t" in
      docs:web) TIER=web; TIER_WHY="$f" ;;
      docs:full|web:full) TIER=full; TIER_WHY="$f"; break ;;
    esac
  done < <(git -C "$CODE" diff --name-only "$1" "$2")
  [ $n -gt 0 ] || TIER_WHY="no file changed"
  if [ -n "$force_tier" ]; then TIER=$force_tier; TIER_WHY="--tier $force_tier"; fi
  case $TIER in
    docs) TIER_WHY="$TIER_WHY -> check-arch, check-docs, stale paths; no suite" ;;
    web) TIER_WHY="$TIER_WHY -> docs gates + theta-website tests + app smoke with every smoke page" ;;
    full) TIER_WHY="$TIER_WHY -> local fast gates + the public CI on the exact commit (ci/train-<sha>)" ;;
    full-local) TIER_WHY="$TIER_WHY -> every gate, the whole suite on this Mac" ;;
  esac
}

# ------------------------------------------------------------------ gates
# gates TIER [nightly]: the gates of TIER on the checkout as it is; 0 = pass. On a failure GATE_FAIL names the gate.
GATE_FAIL=
gate_pass() { note "PASS  $1 ($(took))"; }
gate_fail() { GATE_FAIL=$1; note "FAIL  $1 ($(took))"; echo "   log: $LOG" >&2; return 1; }
prune_tmp() {
  # Test runs left temp folders behind (33 GB by 2026-12-17). Since refactor phase 6 every test uses
  # theta_runtime::tempdir::TempDir (removed on drop and on a panic); this prune stays as a backstop (killed tests,
  # older builds). Only those older than six hours, so none in use by a running suite in another slot.
  find "${TMPDIR:-/tmp}" -maxdepth 1 -mmin +360 \( -name 'theta-test-*' -o -name 'theta-*test*' -o -name 'theta-multiway-save*' \
    -o -name 'theta-native-api-*' -o -name 'theta-layout*' -o -name 'theta-iso*' -o -name 'theta_golden_*' \
    -o -name 'theta-integrate-*.log' -o -name 'theta-nightly-*.log' -o -name 'pie-*tests*' -o -name 'pie_pio*' -o -name 'hrc_pio*' \) \
    -exec rm -rf {} + 2>/dev/null || true
}
check_arch() {
  step "check-arch (strict)"
  local rc=0 out arch
  out=$(scripts/check-arch.sh --strict 2>&1) || rc=$?
  printf '%s\n' "$out" >>"$LOG"
  arch=$(printf '%s\n' "$out" | grep "^arch violations" | sed "s/^arch violations: //")
  if [ $rc != 0 ]; then printf '%s\n' "$out" | grep '^ *\[ \]' >&2 || true; gate_fail "check-arch --strict (${arch:-see log})"; return 1; fi
  gate_pass "check-arch: ${arch:-see log}"
}
# The programs the later gates run (theta for check-docs, theta-website for the app smoke, theta-check), built once
# for the whole workspace so every later step runs these binaries instead of a `cargo run -p` / `cargo build -p`
# that resolves features for one package and rebuilds shared crates (C, 2026-12-17).
build_bins() {
  step "build (fast-test, every program)"; wait_bench
  cargo build --profile fast-test --workspace --bins >>"$LOG" 2>&1 || { gate_fail "build"; return 1; }
  gate_pass "build"
}
check_docs() {
  step "check-docs"
  scripts/check-docs.sh "$FT/theta" >>"$LOG" 2>&1 || { gate_fail "check-docs"; return 1; }
  gate_pass "check-docs"
}
stale_paths() {
  step "stale paths"
  scripts/slot.sh verify main >>"$LOG" 2>&1 || { gate_fail "stale paths: scripts/slot.sh clean main, then --gates-only"; return 1; }
  gate_pass "no other checkout's path in the build"
}
app_smoke() { # [all]
  step "app smoke${1:+ (every page)}"
  APP_SMOKE_PAGES=${1:-} scripts/app-smoke.sh "$FT/theta-website" >>"$LOG" 2>&1 || { gate_fail "app smoke (see the log: scripts/app-smoke.sh)"; return 1; }
  gate_pass "app smoke${1:+ (every page)}"
}
suite() { # the nextest suite with the doctests beside it
  local nx=(cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast)
  step "suite (nextest) + doctests beside it"; wait_bench
  cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-run >>"$LOG" 2>&1 || { gate_fail "build tests"; return 1; }   # (--no-fail-fast is refused with --no-run)
  # Doctests are small rustdoc runs, mostly compile time: they use the cores nextest's few long tests leave idle.
  # They start once nextest has its binaries and runs them itself (its cargo has exited and released the build
  # folder's lock, which `cargo test --doc` holds for its whole run).
  local nlog="$LOG.nextest" rc_n=0 rc_d=0
  ( "${nx[@]}" >"$nlog" 2>&1 ) & local npid=$!
  while kill -0 $npid 2>/dev/null && ! grep -q 'Starting' "$nlog" 2>/dev/null; do sleep 1; done
  cargo test --profile fast-test --doc --workspace >>"$LOG.doctests" 2>&1 || rc_d=$?
  wait $npid || rc_n=$?
  cat "$nlog" "$LOG.doctests" >>"$LOG"; rm -f "$nlog" "$LOG.doctests"
  local sum; sum=$(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//')
  [ $rc_n = 0 ] || { gate_fail "nextest ($sum)"; return 1; }
  [ $rc_d = 0 ] || { gate_fail "doctests (see the log)"; return 1; }
  gate_pass "nextest: $sum; doctests"
  # The five slowest tests, from nextest's JUnit report (.config/nextest.toml; nextest writes it under theta/target/).
  grep -o '<testcase name="[^"]*" classname="[^"]*" timestamp="[^"]*" time="[^"]*"' "$THETA/target/nextest/fast-test/junit.xml" 2>/dev/null \
    | sed 's/<testcase name="\([^"]*\)" classname="\([^"]*\)".* time="\([^"]*\)"/\3 \2 \1/' | sort -rn | head -5 \
    | awk '{printf "      slowest: %6.0f s  %s %s\n", $1, $2, $3}' | tee -a "$LOG" || true
}
# The train's own tests on this Mac: the crates its diff touches and every crate that depends on them, their doctests
# (scripts/test-affected.sh against origin/main; a change to Cargo.toml, Cargo.lock or .config/ runs everything).
affected() {
  step "affected tests (scripts/test-affected.sh origin/main)"; wait_bench
  scripts/test-affected.sh origin/main >>"$LOG" 2>&1 || { gate_fail "affected tests ($(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//'))"; return 1; }
  gate_pass "affected tests: $(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//')"
}
# The heavy gate (Kevin 2026-12-18): the public CI on exactly this commit (scripts/ci-branch.sh: theta/ split, secret
# scan, pushed to the mirror as ci/train-<sha>, waited for). Started before the local gates (ci_start), waited for
# after them (ci_wait). INTEGRATE_CI=off, or CI unavailable (exit 3: no gh / remote, push refused, no run, timeout):
# the whole suite runs here instead.
CI_PID= CI_LOG=
ci_start() {
  CI_PID=; CI_LOG="$LOG.ci"
  [ "${INTEGRATE_CI:-on}" != off ] || return 0
  "$THETA/scripts/ci-branch.sh" HEAD --name "train-$(git -C "$CODE" rev-parse --short HEAD)" >"$CI_LOG" 2>&1 &
  CI_PID=$!
  echo "   public CI started for $(git -C "$CODE" rev-parse --short HEAD) (log $CI_LOG)"
}
ci_wait() {
  local rc=0
  step "public CI (scripts/ci-branch.sh)"
  if [ -z "$CI_PID" ]; then note "SKIP  public CI (INTEGRATE_CI=off): the whole suite here"; suite; return; fi
  wait "$CI_PID" || rc=$?
  CI_PID=; cat "$CI_LOG" >>"$LOG"
  case $rc in
    0) gate_pass "public CI: $(grep -E '^ci-branch: run [0-9]+ ' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //')"
       while IFS= read -r k; do note "KNOWN $k (fails on main too; not blocking)"; done < <(grep '^ci-branch: known failure on main' "$CI_LOG" | sed 's/^ci-branch: //') ;;
    3) note "SKIP  public CI unavailable ($(grep 'unavailable' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //')): the whole suite here"
       suite ;;
    *) grep -E '^  (FAILURE|CANCELLED|TIMED_OUT)' "$CI_LOG" | head -8 >&2
       gate_fail "public CI: $(grep -E '^ci-branch: run [0-9]+ ' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //') (failing jobs above; gh run view ID -R kkhuong/theta --log-failed)" ;;
  esac
}
ci_abort() { [ -z "$CI_PID" ] || { kill "$CI_PID" 2>/dev/null; wait "$CI_PID" 2>/dev/null; CI_PID=; }; }
theta_check() {
  [ $check = 1 ] || { note "SKIP  theta-check (--skip-check)"; return 0; }
  step "theta-check"; wait_bench
  "$FT/theta-check" river_polar river_srp turn_srp >>"$LOG" 2>&1 || { gate_fail "theta-check"; return 1; }
  gate_pass "theta-check river_polar river_srp turn_srp"
}
server_tests() {
  step "theta-website tests"; wait_bench
  cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast -E 'package(theta-server)' >>"$LOG" 2>&1 \
    || { gate_fail "theta-website tests ($(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//'))"; return 1; }
  gate_pass "theta-website tests: $(grep -E 'Summary' "$LOG" | tail -1 | sed 's/^ *//')"
}
unsafe_heavy() {
  step "unsafe heavy checks"
  local umods; umods=$(snake scripts/check_unsafe.py modules --base origin/main)
  if [ -z "$umods" ]; then gate_pass "unsafe heavy checks: no module with unsafe sites changed"; return 0; fi
  wait_bench
  scripts/unsafe-checks.sh --changed origin/main >>"$LOG" 2>&1 || { gate_fail "unsafe heavy checks: Miri / ASan / Kani on $(echo $umods) (see log)"; return 1; }
  gate_pass "unsafe heavy checks (Miri, ASan, Kani where installed): $(echo $umods)"
}
gates() { # TIER [nightly]
  GATE_FAIL=
  cd "$THETA"
  prune_tmp
  echo "== gates, tier $1, on $(git rev-parse --short HEAD)" >>"$LOG"
  local rc=0
  check_arch || rc=1
  if [ $rc = 0 ]; then
    case $1 in
      docs) build_bins && check_docs && stale_paths || rc=1 ;;
      web) build_bins && check_docs && server_tests && stale_paths && app_smoke all || rc=1 ;;
      full-local) build_bins && check_docs && suite && stale_paths && theta_check \
              && app_smoke "$([ "${2:-}" = nightly ] && echo all)" && unsafe_heavy || rc=1 ;;
      full) ci_start
            build_bins && check_docs && affected && stale_paths && theta_check && app_smoke && unsafe_heavy && ci_wait || rc=1
            ci_abort ;;
    esac
  fi
  git -C "$THETA" checkout -q -- crates/theta-pio/output.txt 2>/dev/null || true   # UPI tests append to it
  cd "$CODE"
  return $rc
}

# ------------------------------------------------------------------ outcomes
outcome_lines=()
record() { # BRANCH OUTCOME [COMMIT]
  printf '%s\t%s\t%s\t%s\t%s\n' "$(date '+%F %T')" "$1" "$2" "${3:--}" "$LOG" >>"$DONE"
  outcome_lines+=("$(printf '%-34s %s' "$1" "$2${3:+ ($3)}")")
}

# ------------------------------------------------------------------ nightly
if [ $mode = nightly ]; then
  head=$(git rev-parse --short HEAD)
  echo "nightly: the full gates on main $head (log $LOG)"
  rc=0; gates full-local nightly || rc=$?
  stamp=$(date '+%F %T')
  last_pass=$(sed -n 's/^last_pass=//p' "$NIGHTLY_FILE" 2>/dev/null || true)
  if [ $rc = 0 ]; then res=PASS; last_pass="$head $stamp"; else res="FAIL $GATE_FAIL"; fi
  printf 'last_run=%s %s %s\nlast_pass=%s\nlog=%s\n' "$head" "$stamp" "$res" "${last_pass:-none}" "$LOG" >"$NIGHTLY_FILE"
  printf '%s\n' ${summary[@]+"${summary[@]}"}; echo "nightly $res on $head; $NIGHTLY_FILE; log: $LOG"
  exit $rc
fi

# ------------------------------------------------------------------ gates only
if [ $mode = gates ]; then
  classify origin/main HEAD
  echo "tier $TIER: $TIER_WHY" | tee -a "$LOG"
  if ! gates $TIER; then
    [ -f "$PENDING" ] || [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] \
      || pending_write "$(git rev-parse origin/main)" "$(git rev-parse HEAD)" "main (--gates-only)" "$GATE_FAIL"
    printf '%s\n' ${summary[@]+"${summary[@]}"}; echo "log: $LOG" >&2; exit 1
  fi
  [ ! -f "$PENDING" ] || { rm -f "$PENDING"; note "PASS  the pending unverified merge is verified now ($PENDING removed)"; }
  if [ $push = 1 ]; then
    step "push"; git push origin main >>"$LOG" 2>&1 || { note "FAIL  push"; exit 1; }; note "PASS  pushed $(git rev-parse --short HEAD)"
    mirror_push
  fi
  printf '%s\n' ${summary[@]+"${summary[@]}"}; echo "log: $LOG"; exit 0
fi

# ------------------------------------------------------------------ the train
pending_refuse "a merge train (queued branches stay queued)"
mine=("${branches[@]}")
train=()
add_branch() { local b; for b in ${train[@]+"${train[@]}"}; do [ "$b" = "$1" ] && return 0; done; train+=("$1"); }
if [ $mode = train ]; then for b in "${mine[@]}"; do add_branch "$b"; done; fi
if [ $push = 1 ]; then while IFS= read -r b; do [ -n "$b" ] && add_branch "$b"; done < <(drain_queue); fi

if [ ${#train[@]} = 0 ]; then
  # --queue: an earlier run took the branch; report what it did.
  rc=0
  for b in "${mine[@]}"; do
    line=$(awk -F'\t' -v b="$b" '$2 == b' "$DONE" 2>/dev/null | tail -1)
    echo "$b: ${line:-no outcome recorded}" | tr '\t' ' '
    case "$(echo "$line" | cut -f3)" in "merged, pushed"*|"up to date"*) ;; *) rc=1 ;; esac
  done
  exit $rc
fi

[ -z "$(git status --porcelain --untracked-files=no -- theta)" ] || { echo "theta/ has uncommitted changes in $CODE" >&2; exit 1; }
start=$(git rev-parse HEAD)
# The last commit whose gates passed: what origin/main has (commits on local main that are not pushed yet, e.g. a
# merge an older integrate.sh left after a failed gate, count as unverified until this run's gates pass on them).
verified=$(git rev-parse origin/main)
git merge-base --is-ancestor "$verified" HEAD || verified=$start
train_exit() { # a run that ends (or is killed) with unverified merges on local main records them
  local head; head=$(git -C "$CODE" rev-parse HEAD 2>/dev/null) || return 0
  [ -f "$CODE/.git/MERGE_HEAD" ] && git -C "$CODE" merge --abort >/dev/null 2>&1
  [ "$head" = "$verified" ] || [ -f "$PENDING" ] || pending_write "$verified" "$head" "${train[*]}" "${GATE_FAIL:-run ended before its gates passed}"
}
trap 'train_exit; cleanup' EXIT
trap 'exit 130' INT TERM
echo "train: ${train[*]} (log $LOG)"
pending=("${train[@]}")
merged_ok=()      # branches in the passing result
blamed_first=     # the gate of the last failure blamed on the first branch of a round (main may be at fault)
main_bad=
while [ ${#pending[@]} -gt 0 ]; do
  round=(); shas=("$(git rev-parse HEAD)")
  for b in "${pending[@]}"; do
    step "merge $b"
    if ! git rev-parse -q --verify "refs/heads/$b" >/dev/null; then record "$b" "missing (no such branch)"; continue; fi
    if git merge-base --is-ancestor "$b" HEAD; then record "$b" "up to date (nothing to merge)"; continue; fi
    if git merge --no-ff "$b" -m "theta: merge $b" >>"$LOG" 2>&1; then
      round+=("$b"); shas+=("$(git rev-parse HEAD)"); echo "   merged $b ($(git rev-parse --short HEAD))"
    else
      git diff --name-only --diff-filter=U >>"$LOG" 2>&1 || true
      git merge --abort >>"$LOG" 2>&1 || git reset -q --merge >>"$LOG" 2>&1 || true
      record "$b" "conflict (skipped; merge main into it and queue again)"
    fi
  done
  pending=()
  [ ${#round[@]} -gt 0 ] || break
  k=${#round[@]}
  classify origin/main HEAD
  echo "tier $TIER: $TIER_WHY" | tee -a "$LOG"
  if gates $TIER; then merged_ok+=("${round[@]}"); verified=$(git rev-parse HEAD); break; fi
  # Bisect for the first failing prefix: prefix lo passes (lo = 0: the round's base), prefix hi fails.
  lo=0; hi=$k; fails=(); fails[$k]=$GATE_FAIL
  while [ $((hi - lo)) -gt 1 ]; do
    mid=$(( (lo + hi) / 2 ))
    echo "bisect: gating the first $mid of: ${round[*]}" | tee -a "$LOG"
    git reset -q --keep "${shas[$mid]}"
    classify origin/main HEAD
    echo "tier $TIER: $TIER_WHY" | tee -a "$LOG"
    if gates $TIER; then lo=$mid; else hi=$mid; fails[$mid]=$GATE_FAIL; fi
  done
  bad=${round[$((hi - 1))]}
  git reset -q --keep "${shas[$lo]}"; [ $lo = 0 ] || verified=${shas[$lo]}   # prefix 0 is the round's base: verified only if it was
  if [ $hi = 1 ]; then
    if [ -n "$blamed_first" ] && [ "$blamed_first" = "${fails[1]}" ]; then
      # Twice the first branch of a round, for the same gate: is it main itself?
      echo "check: main alone (two rounds failed '${fails[1]}' on their first branch)" | tee -a "$LOG"
      classify origin/main HEAD
      gates full-local || { main_bad=${GATE_FAIL:-?}; verified=$(git rev-parse origin/main); }
    fi
    blamed_first=${fails[1]}
  fi
  if [ -n "$main_bad" ]; then
    for b in "${round[@]:$((hi - 1))}"; do record "$b" "not merged: main itself fails ($main_bad)"; done
    break
  fi
  record "$bad" "gate failed: ${fails[$hi]} (left unmerged)"
  for ((i = 0; i < lo; i++)); do merged_ok+=("${round[$i]}"); done
  pending=("${round[@]:$hi}")
  [ ${#pending[@]} = 0 ] || echo "merging again on the passing prefix: ${pending[*]}" | tee -a "$LOG"
done

result=$(git rev-parse --short HEAD)
pushed=
if [ "$(git rev-parse HEAD)" != "$start" ] && [ $push = 1 ]; then
  step "push"
  if git push origin main >>"$LOG" 2>&1; then pushed=1; note "PASS  pushed $result"; mirror_push; else note "FAIL  push (the merges stay on local main)"; fi
fi
for b in ${merged_ok[@]+"${merged_ok[@]}"}; do
  if [ -n "$pushed" ]; then record "$b" "merged, pushed" "$result"
  elif [ $push = 1 ]; then record "$b" "merged, push failed" "$result"
  else record "$b" "merged (not pushed: no --push)" "$result"; fi
done

printf '%s\n' ${summary[@]+"${summary[@]}"}
echo "branches:"; printf '  %s\n' ${outcome_lines[@]+"${outcome_lines[@]}"}
echo "main: $result; log: $LOG"
# Exit 0 when every branch the caller named went in (or had nothing to merge).
rc=0
for b in "${mine[@]}"; do
  line=$(awk -F'\t' -v b="$b" '$2 == b' "$DONE" 2>/dev/null | tail -1)
  case "$(echo "$line" | cut -f3)" in merged*|"up to date"*) ;; *) rc=1 ;; esac
done
[ -z "$pushed" ] && [ $push = 1 ] && [ "$(git rev-parse HEAD)" != "$start" ] && rc=1
exit $rc
