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
#   scripts/integrate.sh --classify BASE HEAD  the tier a diff would get, file by file (a dry run; no lock)
#   scripts/integrate.sh --ci-kind BASE HEAD   one word: the public CI that diff needs, page, train or full
#   scripts/integrate.sh --self-test           the tier classifier's cases (TIER_CASES)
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
#   1. each branch in order: git merge --no-ff ("theta: merge BRANCH"); a branch that conflicts with main itself
#      (git merge-tree against the round's base) is skipped (outcome "conflict"); one that is clean against main but
#      conflicts with a branch merged before it in this train is deferred: queued again for the next train ("DEFER"
#      in the summary, no outcome recorded; its --queue waiter keeps waiting); a branch with nothing new is "up to date";
#   2. the gates, once, on the result, at the tier of the whole diff (below);
#      in a train that mixes docs-only branches with others, the docs-only ones go first as their own round
#      (check-arch, pushed at once), so they never wait for the others' CI;
#   3. a failed gate bisects: the train is cut to its first half (git reset --keep, which never touches other
#      projects' files) and gated again, halving until the first failing branch is found; that branch stays unmerged
#      (outcome "gate failed: GATE"), the branches after it are merged again on the passing prefix and gated again;
#      a failed local gate (anything but the public CI) is bisected with the local gates alone, no CI per prefix;
#      then the round without that branch is merged again from its base and gated whole, CI included;
#   4. with --push: git push origin main of the passing result. The summary lists every branch's outcome.
#   5. after a push (here and in `--gates-only --push`): the public mirror (the owner 2026-12-18; github.com/kkhuong/theta,
#      remote mirror-theta, free CI on every change): `git subtree split --prefix=theta`, scripts/secret-scan.sh on
#      the commits the mirror does not have yet, then git push mirror-theta SPLIT:main. Skipped at once when the
#      mirror's tree already equals theta/'s. A mirror failure leaves the merge as it is ("FAIL  mirror" in the
#      summary, exit code unchanged); the next push retries, since the split always holds all of theta's history.
# Parking (the owner 2026-12-20): while a train waits for its public CI it releases the lock (local main back to the
# round's base, state in ~/Code/.integrate_parked), so a docs-only train whose files the parked train does not touch
# can merge and push meanwhile; other branches wait in the queue. When CI ends the parked train takes the lock back;
# if only such docs commits landed, it merges main into its tested result and pushes without re-gating, otherwise
# (or on a conflict) it merges again on the new main and gates again. Details at park() below; scenario test:
# scripts/test-integrate.sh (CI's lint job).
# Fix a failed branch in its slot and queue it again. If two rounds blame their first branch for the same gate, the
# run gates main alone; when main itself fails it stops (fix main, then `--gates-only --push`).
#
# Risk tiers (the owner 2026-12-17, by risk since 2026-12-20: "be smart on what to test"): the diff to be pushed
# (origin/main..result) picks the gates by what its files can break; the run prints the tier and the file that
# decided it (the highest tier of any file wins; paths outside theta/ do not count). tier_of() below is the table,
# its cases are TIER_CASES (`--self-test`, also in CI's lint job and at the start of every train: if it fails,
# everything gates at full). `--classify BASE HEAD` prints a diff's tier file by file. --tier T overrides.
#   tier     files                                             gates
#   docs     *.md / *.tex / *.pdf / *.bib, docs/, pdf/, results/  check-arch only (15 s, builds nothing). No build, no
#            (but the results folders a crate reads), LICENSE,    bench wait, no public CI; the push carries
#            NOTICE, .gitignore                                   [skip ci], so main's CI skips it too.
#   scripts  scripts no gate, test or merge-path CI job runs      check-arch + their syntax (bash -n, shellcheck -S
#            (NO_GATE_SCRIPTS)                                    error where installed, node --check, snake parse).
#                                                                 No build, no bench wait, no CI, [skip ci].
#   web      crates/theta-server/{web,types}/**, the app's smoke pages    check-arch, one fast-test build, stale paths, the
#                                                                 app smoke with every smoke page. No Rust suite, no
#                                                                 CI before the merge (main's push runs it all).
#   code     Rust, gate scripts, safety/, version.txt, programs   local: check-arch, script syntax, the build,
#            .toml, docs/operations.md and docs/USAGE.md (a test  check-docs, the train's affected tests
#            and check-docs read them), the results folders the   (scripts/test-affected.sh origin/main), stale
#            code reads; anything not listed                      paths, the app smoke, the unsafe heavy checks
#                                                                 when a module with unsafe sites changed; and the
#                                                                 public CI's core jobs (ci/train-<sha>: the suite
#                                                                 on Linux x86_64, lint, theta-check,
#                                                                 windows-first), started first, waited for last.
#   golden   goldens (*/tests/golden/) and fixtures/              as code where no crate's code changed with them (main's
#                                                                 push compares them on the other systems); with code: full.
#   full     .github/, Cargo.toml / Cargo.lock (any crate's),     as code, but all of the public CI on the train
#            .cargo/, .config/, toolchain, .gitattributes,        (ci/full-<sha>: every OS, gpu, setup; Intel macOS
#            the desktop schemas, setup / build-native scripts,   in the nightly only).
#            goldens or fixtures together with code
#   full-local  (--tier full-local; the nightly; the "is main itself bad" check) every gate on this Mac: check-arch,
#            the build, check-docs, the nextest suite with the doctests beside it, stale paths, theta-check
#            (river_polar river_srp turn_srp), the app smoke, the unsafe heavy checks (Miri, ASan, Kani's light ones).
# The public CI's branch is ci/KIND-<sha> (ci_kind_of below; --ci-kind BASE HEAD prints KIND): page where only the app, its tests, docs and
# results changed (scripts/page-tests.sh and lint, one part), train for other code, full for tier full. When in doubt, train.
# No test twice (the owner 2026-12-20): theta-check runs in the public CI, not here (here only when CI is unavailable,
# exit 3, or INTEGRATE_CI=off: then the whole suite and theta-check run here instead).
# After the merge, main's push runs what the train did not wait for (the Windows, macOS arm64 and Linux arm64 suites, gpu, setup,
# perf, satellites, windows-gnu, x86-64-v3), and the nightly schedule everything (Intel macOS, Miri / ASan on every
# unsafe module); ci.yml's main-report job sums each run up. Every run of this script warns at its start and in its summary when main's latest finished CI run failed,
# naming the jobs and the run: fix it or report it (docs/agents.md section 9).
# Quarantined gates (QUARANTINE, known flaky: the app smoke) are retried once; a pass on the retry is FLAKY, not a
# failure.
# --nightly: the full-local tier with every smoke page; writes $TMPDIR/theta-nightly-<time>.log and
# ~/Code/.integrate_nightly (last_run, last_pass commit, log).
#
# Every cargo step waits while a timing run holds the benchmark lock (scripts/bench.sh wait: in the night window
# 22:00-08:00 any holder; by day only a BENCH_ANYTIME timing run); docs and scripts trains run no cargo step, so they
# never wait for it. --skip-check skips theta-check (it needs network the first time to fetch postflop-solver). The
# log goes to $TMPDIR/theta-integrate-<time>.log.
# This script copies itself to a temporary file and runs from there, so a merge that changes it cannot change the
# running copy (bash reads a script while it runs).
set -euo pipefail

if [ -z "${THETA_INTEGRATE_COPY:-}" ]; then
  export THETA_INTEGRATE_SRC; THETA_INTEGRATE_SRC=$(cd "$(dirname "$0")/.." && pwd)
  _copy=$(mktemp "${TMPDIR:-/tmp}/theta-integrate-self.XXXXXX")
  cp "$0" "$_copy"
  THETA_INTEGRATE_COPY=$_copy exec bash "$_copy" "$@"
fi
SELF_COPY=$THETA_INTEGRATE_COPY; unset THETA_INTEGRATE_COPY
SRC_THETA=${THETA_INTEGRATE_SRC:-}

CODE=${INTEGRATE_CODE:-$HOME/Code}
THETA=$CODE/theta
ILOCK=$CODE/.integrate_lock
QUEUE=$CODE/.integrate_queue
DONE=$CODE/.integrate_done
NIGHTLY_FILE=$CODE/.integrate_nightly
PENDING=$CODE/.integrate_pending
PARKED=$CODE/.integrate_parked
SMOKE_DIR=results/gui_merge_2026-12-16/smoke
# Scripts that no gate, CI job on the merge path, test or build runs: a change to them alone is tier scripts (their
# syntax is checked). Any other script is code (full for the setup scripts, which only CI's setup jobs run).
NO_GATE_SCRIPTS="bench_util.py ship.sh soak.sh linux-test.sh cross-check.sh eval-exhaustive.sh referee_par.sh
referee_ranges.js referee_report.js compare_gtow.js gtow_fixtures.js build-pdfs.sh gpu-cloud/bench_gpu.sh gpu-cloud/runpod.sh
gpu-cloud/nvidia_vulkan.sh perf-ci.sh perf_ci.py perf_calib.rs"

push=0; check=1; mode=train; branches=(); run_cmd=(); force_tier=
usage() { sed -n '2,/^set /p' "$0" | grep '^#' | sed 's/^# \{0,1\}//'; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --push) push=1 ;; --skip-check) check=0 ;; --gates-only) mode=gates ;; --nightly) mode=nightly ;;
    --train) ;; --queue) mode=queue; push=1 ;; --drop-pending) mode=drop ;;
    --tier) shift; force_tier=${1:-}; case "$force_tier" in full|full-local|code|web|scripts|docs) ;; *) echo "--tier full|full-local|code|web|scripts|docs" >&2; exit 2 ;; esac ;;
    --self-test) mode=selftest ;; --classify) mode=classify ;; --ci-kind) mode=cikind ;;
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
  classify|cikind) [ ${#branches[@]} = 2 ] || usage ;;
esac

# ------------------------------------------------------------------ tiers
# Risk tiers (the owner 2026-12-20: "be smart on what to test"; the header's table): what a path can break decides the
# gates. tier_of PATH (theta-relative) prints docs, scripts, web, code or full. Order matters: the first match wins.
# A path is docs-tier only if no build, test or gate reads it; when unsure, code.
TIER_RANK_docs=0 TIER_RANK_scripts=1 TIER_RANK_web=2 TIER_RANK_code=3 TIER_RANK_golden=4 TIER_RANK_full=5 TIER_RANK_full_local=6
# results/ folders the code reads (a path literal "../results/X" or "results/X" in a crate's .rs, tests and examples
# included: cargo test builds the examples; tracked files only); every other results/ path is docs-tier. Computed once
# per run.
RESULTS_READ=
results_read() {
  [ -n "$RESULTS_READ" ] || RESULTS_READ=" $(git -C "$THETA" grep -hoE '(\.\./|")results/[A-Za-z0-9_.-]+' -- 'crates/**.rs' 2>/dev/null \
    | sed 's|.*results/||' | sort -u | tr '\n' ' ') -"
  echo "$RESULTS_READ"
}
tier_of() {
  local p=$1 top
  case "$p" in
    # Everything every platform builds or compares: all of CI on the train, every OS (ci/full-<sha>).
    .github/*|Cargo.toml|Cargo.lock|crates/*/Cargo.toml|rust-toolchain*|.cargo/*|.config/*|.gitattributes \
      |crates/theta-desktop/gen/schemas/*|scripts/setup.sh|scripts/setup.ps1|scripts/build-native.sh|scripts/build-native.ps1)
      echo full; return ;;
    fixtures/*|*/tests/golden/*) echo golden; return ;;   # classify makes it code or full, by what changed with it
    docs/operations.md|docs/USAGE.md) echo code; return ;;   # theta-api's reference test / check-docs read them
    "$SMOKE_DIR"/*|crates/theta-server/web/*|crates/theta-server/types/*) echo web; return ;;
    results/*)
      top=${p#results/}; top=${top%%/*}
      case "$(results_read)" in *" $top "*) echo code ;; *) echo docs ;; esac; return ;;
    skills/*) echo code; return ;;   # theta-cli's tests/skill.rs runs its commands
    *.md|*.tex|*.pdf|*.bib|pdf/*|docs/*|LICENSE|NOTICE|.gitignore) echo docs; return ;;
    scripts/*)
      case " $(echo $NO_GATE_SCRIPTS) " in *" ${p#scripts/} "*) echo scripts ;; *) echo code ;; esac; return ;;
  esac
  echo code
}
# The public CI a path needs: page, train or full. page: the app, its tests, docs and results no crate reads; what reads them runs there
# (scripts/page-tests.sh, whose --self-test finds a reader it does not run). Everything else that is not tier full: train. (Goldens and fixtures with
# a crate's code: full, by classify_files.)
ci_kind_of() {
  case "$(tier_of "$1")" in
    full) echo full ;;
    docs|web) echo page ;;
    code) case "$1" in crates/theta-server/tests/*|docs/operations.md|docs/USAGE.md) echo page ;; *) echo train ;; esac ;;
    *) echo train ;;
  esac
}
# classify BASE HEAD: sets TIER (the highest tier of the diff's theta/ paths), TIER_WHY (the file that decided it), CI_KIND (the public CI it
# needs) and TIER_FILES (the changed theta/ paths, theta-relative; of a moved file both, the place it left counts too).
classify() { classify_files < <(git -C "$CODE" -c core.quotePath=false diff --name-only --no-renames "$1" "$2"); }
# The same for the paths on standard input. Those outside theta/ (other projects' commits on local main) do not count.
classify_files() {
  local f p t n=0 best=-1 r trains=0 code=
  TIER=docs; TIER_WHY="only docs and results"; TIER_FILES=
  while IFS= read -r f; do
    case "$f" in theta/*) p=${f#theta/} ;; *) continue ;; esac
    n=$((n + 1)); TIER_FILES="$TIER_FILES$p"$'\n'
    t=$(tier_of "$p"); eval "r=\$TIER_RANK_$t"
    if [ "$r" -gt "$best" ]; then best=$r; TIER=$t; TIER_WHY=$f; fi
    [ "$(ci_kind_of "$p")" = page ] || trains=1
    # (Scripts and safety/ change no answer. A crate's tests count as its code, and so does whatever is not listed.)
    case "$t $p" in "code scripts/"*|"code safety/"*) ;; "code "*) [ "$(ci_kind_of "$p")" = page ] || code=$f ;; esac
  done
  [ $n -gt 0 ] || TIER_WHY="no file changed"
  # Recorded answers that change with the code that gives them can change differently on another system: every system before the landing.
  if [ "$TIER" = golden ] && [ -n "$code" ]; then TIER=full; TIER_WHY="$TIER_WHY with $code"
  elif [ "$TIER" = golden ]; then TIER=code; fi
  if [ "$SELF_TEST_OK" != 1 ] && [ "$TIER" != full ]; then TIER=full; TIER_WHY="the tier self-test failed (scripts/integrate.sh --self-test)"; fi
  if [ -n "$force_tier" ]; then TIER=$force_tier; TIER_WHY="--tier $force_tier"; fi
  CI_KIND=train
  if [ "$TIER" = full ]; then CI_KIND=full
  elif [ -z "$force_tier" ] && [ $n -gt 0 ] && [ $trains = 0 ]; then CI_KIND=page; fi
  case $TIER in
    docs) TIER_WHY="$TIER_WHY -> check-arch only; no build, no bench wait, no CI (main's CI skipped too)" ;;
    scripts) TIER_WHY="$TIER_WHY -> check-arch + the changed scripts' syntax; no build, no bench wait, no CI" ;;
    web) TIER_WHY="$TIER_WHY -> check-arch + build + app smoke with every smoke page; no Rust suite, no CI" ;;
    code) if [ $CI_KIND = page ]; then TIER_WHY="$TIER_WHY -> local fast gates + the public CI's page part (ci/page-<sha>: the app's tests, what reads the docs, lint)"
          else TIER_WHY="$TIER_WHY -> local fast gates + the public CI's core jobs (ci/train-<sha>: the Linux x86_64 suite, lint, theta-check, windows-first)"; fi ;;
    full) TIER_WHY="$TIER_WHY -> local fast gates + all of the public CI on every OS (ci/full-<sha>)" ;;
    full-local) TIER_WHY="$TIER_WHY -> every gate, the whole suite on this Mac" ;;
  esac
}
# The classifier's own test (run at the start of every train; a failure gates everything at tier full): PATH TIER [CI KIND, where it is not
# the tier's own: page for docs and web, train for scripts, code and golden, full for full].
TIER_CASES="
results/gpu_cloud/ledger.tsv docs
results/gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090/README.md docs
results/models_2026-12-15/e5_vault_population.json code
results/leafnet_2026-12-14/net.tdat code
results/perf_ci/baseline.json docs
results/integration_2026-12-16.md docs
results/gui_merge_2026-12-16/smoke/home.js web
README.md docs
CLAUDE.md docs
crates/theta-postflop/README.md docs
docs/ROADMAP.md docs
docs/paper/theta.tex docs
docs/paper/data/fig1.dat docs
docs/architecture/theta_architecture.tex docs
docs/design/brand/make.sh docs
docs/operations.md code page
docs/USAGE.md code page
pdf/theta_paper.pdf docs
LICENSE docs
.gitignore docs
crates/theta-server/web/app/js/main.js web
crates/theta-server/types/unchecked.txt web
crates/theta-server/tests/play_model.mjs code page
crates/theta-server/tests/data/sims_report/a.json code page
crates/theta-server/tests/golden/x.json golden
crates/theta-server/src/http.rs code
crates/theta-server/Cargo.toml full
crates/theta-api/tests/play_model.mjs code
crates/theta-postflop/src/lib.rs code
crates/theta-api/tests/reference.rs code
safety/unsafe_sites.toml code
version.txt code
programs.toml code
scripts/ship.sh scripts
scripts/compare_gtow.js scripts
scripts/gpu-cloud/runpod.sh scripts
scripts/check-arch.sh code
scripts/integrate.sh code
scripts/bench.sh code
scripts/secret-scan.sh code
scripts/path-scan.sh code
scripts/some_new_script.sh code
scripts/setup.sh full
scripts/build-native.ps1 full
fixtures/selfplay_3way_pko.hrcz golden
fixtures/gtow/README.md golden
crates/theta-api/tests/golden/expected/x.json golden
crates/theta-cli/Cargo.toml full
Cargo.lock full
.github/workflows/ci.yml full
.config/nextest.toml full
.cargo/config.toml full
.gitattributes full
"
# And of whole diffs: TIER CI_KIND PATH...
DIFF_CASES="
code train crates/theta-api/tests/golden/expected/x.json
code train fixtures/gtow/a.json crates/theta-cli/tests/golden/y.txt results/note.md
code train crates/theta-api/tests/golden/expected/x.json docs/operations.md crates/theta-server/web/app/js/main.js
code train crates/theta-api/tests/golden/expected/x.json crates/theta-server/tests/play_model.mjs
code train crates/theta-api/tests/golden/expected/x.json scripts/check-arch.sh
full full crates/theta-api/tests/golden/expected/x.json crates/theta-postflop/src/lib.rs
full full crates/theta-postflop/src/lib.rs crates/theta-api/tests/golden/expected/x.json
full full fixtures/gtow/a.json crates/theta-api/tests/reference.rs
full full crates/theta-api/tests/golden/expected/x.json version.txt
full full crates/theta-api/tests/golden/expected/x.json datagen/fixtures/kinds.json
code train crates/theta-api/tests/golden/expected/x.json safety/unsafe_sites.toml
full full crates/theta-api/tests/golden/expected/x.json Cargo.lock
full full crates/theta-postflop/src/lib.rs .github/workflows/ci.yml
code train crates/theta-postflop/src/lib.rs docs/ROADMAP.md
code page docs/USAGE.md crates/theta-server/web/app/js/main.js
docs page docs/ROADMAP.md
"
SELF_TEST_OK=1
tier_self_test() { # quiet unless a case fails or VERBOSE=1; 0 = every case right
  # The rules, not the repository's state: the read results folders are fixed here (models_*, leafnet_* as read).
  local p want kind got paths bad=0 saved=$RESULTS_READ
  RESULTS_READ=" models_2026-12-15 leafnet_2026-12-14 -"
  while read -r p want kind; do
    [ -n "$p" ] || continue
    [ -n "$kind" ] || case $want in docs|web) kind=page ;; full) kind=full ;; *) kind=train ;; esac
    got=$(ci_kind_of "$p")
    [ "$got" = "$kind" ] || { echo "tier self-test: $p needs the public CI $got, expected $kind" >&2; bad=1; }
    got=$(tier_of "$p")
    if [ "$got" != "$want" ]; then echo "tier self-test: $p -> $got, expected $want" >&2; bad=1
    elif [ "${VERBOSE:-0}" = 1 ]; then printf '  %-8s %s\n' "$got" "$p"; fi
  done <<< "$TIER_CASES"
  while read -r want kind paths; do
    [ -n "$paths" ] || continue
    got=$(force_tier=; SELF_TEST_OK=1; classify_files < <(printf 'theta/%s\n' $paths); echo "$TIER $CI_KIND")
    [ "$got" = "$want $kind" ] || { echo "tier self-test: $paths together -> $got, expected $want $kind" >&2; bad=1; }
  done <<< "$DIFF_CASES"
  RESULTS_READ=$saved
  return $bad
}

# --self-test: the tier classifier's cases (no lock, no git; CI's lint job runs it too). --classify BASE HEAD: the
# tier of a diff, every changed theta/ file with its own tier (a dry run; no lock); --ci-kind: only the public CI it needs, one word. Both read
# this checkout's repository where there is no ~/Code (a cloud session), and refuse a commit that is not there: an unread diff is not an empty one.
if [ $mode = selftest ]; then
  [ -d "$THETA/crates" ] || THETA=$SRC_THETA
  rm -f "$SELF_COPY"
  if tier_self_test; then echo "tier self-test: $(grep -c . <<< "$TIER_CASES$DIFF_CASES") cases pass"; exit 0; fi
  exit 1
fi
if [ $mode = classify ] || [ $mode = cikind ]; then
  rm -f "$SELF_COPY"
  [ -d "$THETA/crates" ] || { THETA=$SRC_THETA; CODE=$(git -C "$THETA" rev-parse --show-toplevel); }
  for b in "${branches[@]}"; do
    git -C "$CODE" rev-parse -q --verify "$b^{commit}" >/dev/null || { echo "no commit $b in $CODE" >&2; exit 2; }
  done
  tier_self_test || SELF_TEST_OK=0
  classify "${branches[0]}" "${branches[1]}"
  if [ $mode = cikind ]; then echo $CI_KIND; exit 0; fi
  while IFS= read -r f; do [ -n "$f" ] && printf '  %-8s %s\n' "$(tier_of "$f")" "$f"; done <<< "$TIER_FILES"
  echo "tier $TIER: $TIER_WHY"; exit 0
fi

cleanup() { rm -f "$SELF_COPY"; [ "$(cat "$ILOCK/pid" 2>/dev/null)" != $$ ] || rm -rf "$ILOCK"; }
trap cleanup EXIT

# ------------------------------------------------------------------ the queue
qtime=$(date '+%F %T')   # a queued branch's outcome is the first line in .integrate_done after this time
if [ $mode = queue ] && [ "${INTEGRATE_REQUEUED:-}" = 1 ]; then
  unset INTEGRATE_REQUEUED   # the branches are queued already (deferred by a train): only wait for the outcome
elif [ $mode = queue ]; then
  for b in "${branches[@]}"; do
    git -C "$CODE" rev-parse -q --verify "refs/heads/$b" >/dev/null || { echo "no branch $b" >&2; exit 2; }
    printf '%s\t%s\t%s\n' "$b" $$ "$qtime" >>"$QUEUE"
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
requeue() { # B...: back into the queue (appended: never loses a concurrent append), for the next train
  local b; for b in "$@"; do [ -n "$b" ] && printf '%s\t%s\t%s\n' "$b" "requeued-by-$$" "$(date '+%F %T')" >>"$QUEUE"; done; return 0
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
  # e.g. hiros-rs committed on local main and not pushed yet) are not unverified theta work (the owner 2026-12-18).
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
# A parked train (below, "Parking") has released the lock while its public CI runs; ~/Code/.integrate_parked holds
# its state. While it is parked: --gates-only, --nightly and --drop-pending wait for it; once it asks to resume
# (resume=1) nobody else takes the lock; a parked train whose process is gone is recovered by the next lock holder
# (its branches go back into the queue: local main never holds a parked train's merges).
parked_get() { sed -n "s/^$1=//p" "$PARKED" 2>/dev/null | tail -1; }
parked_alive() { # another process's train is parked and still running
  [ -f "$PARKED" ] || return 1
  local pid; pid=$(parked_get pid)
  [ -n "$pid" ] && [ "$pid" != $$ ] && kill -0 "$pid" 2>/dev/null
}
lock_blocked() { # 0 = do not take the lock now
  parked_alive || return 1
  [ "$(parked_get resume)" = 1 ] && return 0
  case $mode in gates|nightly|drop) return 0 ;; esac
  return 1
}
parked_recover() {
  [ -f "$PARKED" ] || return 0
  local pid; pid=$(parked_get pid)
  [ "$pid" != $$ ] || return 0
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && return 0
  echo "   integrate: the parked train of process $pid is gone; its branches go back into the queue: $(parked_get branches)" >&2
  requeue $(parked_get branches)
  rm -f "$PARKED"
}
take_integrate_lock() {
  local n=0 m=0
  while :; do
    if lock_blocked; then
      [ $m = 0 ] && echo "   integrate: a parked train ($(parked_get branches)) is resuming or must finish first; waiting" >&2; m=1
      sleep "${INTEGRATE_POLL:-10}"; continue
    fi
    mkdir "$ILOCK" 2>/dev/null && break
    local pid; pid=$(cat "$ILOCK/pid" 2>/dev/null || echo)
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      echo "   integrate lock: owner $pid is gone; taking it over" >&2; rm -rf "$ILOCK"; continue
    fi
    [ $n = 0 ] && echo "   integrate lock held by $(cat "$ILOCK/owner" 2>/dev/null || echo '?'); waiting" >&2; n=1
    sleep "${INTEGRATE_POLL:-20}"
  done
  echo $$ >"$ILOCK/pid"
  echo "$$ $mode ${branches[*]:-${run_cmd[*]:-}} $(date '+%F %T')" >"$ILOCK/owner"
  parked_recover
}
release_integrate_lock() { [ "$(cat "$ILOCK/pid" 2>/dev/null)" != $$ ] || rm -rf "$ILOCK"; }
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
# scripts/pre-ci.sh on HEAD before anything is pushed to origin main (the same cheap checks CI runs; check-arch above already
# ran, this adds secrets, home paths, script syntax). Refuses the push; PRE_CI_SKIP="reason" overrides it, logged.
pre_ci_guard() {
  local out
  [ -z "${INTEGRATE_FAKE_GATES:-}" ] || [ -n "${INTEGRATE_PRE_CI_CMD:-}" ] || return 0   # test-integrate.sh: no real tree to check
  out=$(${INTEGRATE_PRE_CI_CMD:-"$THETA/scripts/pre-ci.sh" --no-ops} 2>&1) || { printf '%s\n' "$out" | tee -a "$LOG" >&2; note "FAIL  scripts/pre-ci.sh refused the push (nothing pushed)"; return 1; }
  printf '%s\n' "$out" >>"$LOG"
}
check_arch() {
  step "check-arch (strict)"
  local rc=0 out arch
  out=$(scripts/check-arch.sh --strict 2>&1) || rc=$?
  printf '%s\n' "$out" >>"$LOG"
  arch=$(printf '%s\n' "$out" | grep "^arch violations" | sed "s/^arch violations: //")
  if [ $rc != 0 ]; then printf '%s\n' "$out" | grep '^ *\[ \]' >&2 || true; gate_fail "check-arch --strict (${arch:-see log})"; return 1; fi
  # No home folder with a user name in the lines this run would publish (scripts/path-scan.sh).
  if git rev-parse -q --verify origin/main >/dev/null; then
    out=$(scripts/path-scan.sh origin/main HEAD 2>&1) || { printf '%s\n' "$out" | tee -a "$LOG" >&2; gate_fail "path-scan (home paths, files above)"; return 1; }
  fi
  gate_pass "check-arch: ${arch:-see log}"
}
# pre_ci_train: the guard for a train that has merged. On a refusal local main goes back to where this run started
# (git reset --keep $start), the merged branches are recorded as not merged, and nothing stays unverified on local main.
pre_ci_train() {
  pre_ci_guard && return 0
  local b
  git reset -q --keep "$start" >>"$LOG" 2>&1 || note "WARN  could not move local main back to ${start:0:7} (git reset --keep refused)"
  for b in ${merged_ok[@]+"${merged_ok[@]}"} ${round[@]+"${round[@]}"}; do record "$b" "refused by pre-ci, not merged"; done
  verified=$(git rev-parse origin/main); git merge-base --is-ancestor "$verified" HEAD || verified=$start   # train_exit then records no pending merge
  merged_ok=(); note "FAIL  local main restored to ${start:0:7}; nothing from this run is left on it"
  main_ci_note; printf '%s\n' ${summary[@]+"${summary[@]}"}
  echo "branches:"; printf '  %s\n' ${outcome_lines[@]+"${outcome_lines[@]}"}; echo "log: $LOG" >&2
  exit 1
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
app_types() {
  step "app types"
  scripts/check-app-types.sh >>"$LOG" 2>&1 || { gate_fail "app types (see the log: scripts/check-app-types.sh)"; return 1; }
  gate_pass "app types"
}
stale_paths() {
  step "stale paths"
  scripts/slot.sh verify main >>"$LOG" 2>&1 || { gate_fail "stale paths: scripts/slot.sh clean main, then --gates-only"; return 1; }
  gate_pass "no other checkout's path in the build"
}
# Quarantined (known flaky) gates (the owner 2026-12-20: one flake must not fail a 45-minute train): retried once; a pass
# on the retry is reported as FLAKY and does not block. Add a gate here only with the flake's evidence in a results
# note, and fix the flake later. app smoke: "server did not start" (2026-12-20, a README-only train failed on it).
QUARANTINE="app smoke"
app_smoke() { # [all]
  step "app smoke${1:+ (every page)}"
  if ! APP_SMOKE_PAGES=${1:-} scripts/app-smoke.sh "$FT/theta-website" >>"$LOG" 2>&1; then
    case " $QUARANTINE " in *" app smoke "*) ;; *) gate_fail "app smoke (see the log: scripts/app-smoke.sh)"; return 1 ;; esac
    echo "== app smoke: failed once; quarantined gate, retrying" >>"$LOG"
    APP_SMOKE_PAGES=${1:-} scripts/app-smoke.sh "$FT/theta-website" >>"$LOG" 2>&1 \
      || { gate_fail "app smoke, twice (see the log: scripts/app-smoke.sh)"; return 1; }
    note "FLAKY app smoke: failed once, passed on the retry (quarantine list in integrate.sh)"
  fi
  gate_pass "app smoke${1:+ (every page)}"
}
# The changed scripts' syntax (every tier; seconds): bash -n (and shellcheck -S error where installed) for .sh,
# node --check for .js, a parse for .py / .sn (snake), perl -c for .pl. Files under scripts/ only.
syntax_check() {
  local f bad= n=0
  while IFS= read -r f; do
    case "$f" in scripts/*) ;; *) continue ;; esac
    [ -f "$THETA/$f" ] || continue
    case "$f" in
      *.sh) n=$((n + 1))
            if ! bash -n "$THETA/$f" 2>>"$LOG"; then bad="$bad $f"
            elif command -v shellcheck >/dev/null; then shellcheck -S error "$THETA/$f" >>"$LOG" 2>&1 || bad="$bad $f"; fi ;;
      *.js) n=$((n + 1)); node --check "$THETA/$f" 2>>"$LOG" || bad="$bad $f" ;;
      *.py|*.sn) n=$((n + 1)); snake -c 'import ast, sys; ast.parse(open(sys.argv[1]).read(), sys.argv[1])' "$THETA/$f" 2>>"$LOG" || bad="$bad $f" ;;
      *.pl) n=$((n + 1)); perl -c "$THETA/$f" >>"$LOG" 2>&1 || bad="$bad $f" ;;
    esac
  done <<< "$TIER_FILES"
  [ $n -gt 0 ] || return 0
  step "script syntax"
  [ -z "$bad" ] || { gate_fail "script syntax:$bad"; return 1; }
  gate_pass "script syntax ($n changed scripts)"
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
# The heavy gate (the owner 2026-12-18): the public CI on exactly this commit (scripts/ci-branch.sh: theta/ split, secret
# scan, pushed to the mirror as ci/KIND-<sha>, waited for). Started before the local gates (ci_start), waited for
# after them (ci_wait). INTEGRATE_CI=off, or CI unavailable (exit 3: no gh / remote, push refused, no run, timeout):
# the whole suite runs here instead.
CI_PID= CI_LOG=
# Tier code pushes ci/train-<sha> (ci.yml runs only the core jobs there: the Linux x86_64 suite, lint, theta-check and
# windows-first), or ci/page-<sha> where classify said so (CI_KIND: the app's tests, what reads the docs, lint); tier full
# pushes ci/full-<sha> (every OS, the gpu and setup jobs: what main's push runs, but Intel macOS). The exact commit (a hash, not HEAD) is split.
# BISECT_LOCAL=1 (a bisect hunting a failed local gate, below): no public CI at all; the train is gated with it
# once the failing branch is out.
BISECT_LOCAL=
ci_start() { # TIER
  CI_PID=; CI_LOG="$LOG.ci"
  [ -z "$BISECT_LOCAL" ] || return 0
  [ "${INTEGRATE_CI:-on}" != off ] || return 0
  local sha kind=train; sha=$(git -C "$CODE" rev-parse HEAD); [ "$1" = full ] && kind=full
  [ "$1" = code ] && [ "$CI_KIND" = page ] && kind=page
  ${INTEGRATE_CI_CMD:-"$THETA/scripts/ci-branch.sh"} "$sha" --name "$kind-${sha:0:7}" >"$CI_LOG" 2>&1 &
  CI_PID=$!
  echo "   public CI ($kind) started for ${sha:0:7} (log $CI_LOG)"
}
ci_wait() {
  local rc=0
  step "public CI (scripts/ci-branch.sh)"
  if [ -n "$BISECT_LOCAL" ]; then note "SKIP  public CI (bisecting a failed local gate: CI gates the train once the branch is out)"; return 0; fi
  if [ -z "$CI_PID" ]; then note "SKIP  public CI (INTEGRATE_CI=off): the whole suite and theta-check here"; suite && theta_check; return; fi
  park
  wait "$CI_PID" || rc=$?
  CI_PID=; cat "$CI_LOG" >>"$LOG"
  unpark $rc
  if [ -n "$REGATE" ]; then
    case $rc in 0|3) ;; *) REGATE_FAIL="public CI: $(grep -E '^ci-branch: run [0-9]+ ' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //')" ;; esac
    if [ -n "$REGATE_FAIL" ]; then note "MOVED main changed during the CI wait and the CI failed: the train is merged again on the new main and bisected"
    else note "MOVED main changed during the CI wait by more than docs-only files this train does not touch: the train is merged again on it and gated again"; fi
    return 1
  fi
  case $rc in
    0) gate_pass "public CI: $(grep -E '^ci-branch: run [0-9]+ ' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //')"
       while IFS= read -r k; do note "KNOWN $k (fails on main too; not blocking)"; done < <(grep '^ci-branch: known failure on main' "$CI_LOG" | sed 's/^ci-branch: //') ;;
    3) note "SKIP  public CI unavailable ($(grep 'unavailable' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //')): the whole suite and theta-check here"
       suite && theta_check ;;
    *) grep -E '^  (FAILURE|CANCELLED|TIMED_OUT)' "$CI_LOG" | head -8 >&2
       gate_fail "public CI: $(grep -E '^ci-branch: run [0-9]+ ' "$CI_LOG" | tail -1 | sed 's/^ci-branch: //') (failing jobs above; gh run view ID -R kkhuong/theta --log-failed)" ;;
  esac
}
ci_abort() { [ -z "$CI_PID" ] || { kill "$CI_PID" 2>/dev/null; wait "$CI_PID" 2>/dev/null || true; CI_PID=; }; }
# Parking (the owner 2026-12-20: a docs-only train may cut in front of a train waiting on CI, if it touches none of that
# train's files). The first gate of a round with --push, once its local gates passed and only its public CI is left:
# local main goes back to the round's base (git reset --keep: local main never holds merges whose gates have not
# passed while the lock is free), the state goes to ~/Code/.integrate_parked (pid, base, the tested tip, branches),
# and the integrate lock is released. Meanwhile the next lock holder may run a train of docs-tier branches whose
# files the parked train does not change (others wait in the queue). When CI ends the parked run sets resume=1 (no
# one else takes the lock then), takes the lock and:
#   main unchanged                      -> local main back to the tested tip; the gate's result as usual;
#   CI passed (or unavailable) and main  -> the tested tip, then main merged into it ("theta: merge main into the
#   moved only by docs-tier files the      train ...", no CI again: those files build nothing), pushed; a conflict
#   train does not touch                   there falls back to the line below;
#   anything else                       -> local main stays as it is now; the round is merged again on it and
#                                          gated again (if its CI had failed, straight to the bisect).
# Only one process writes local main at a time (the lock); a parked run that dies is recovered by the next lock
# holder (its branches requeued). Not when HEAD is no longer the tested tip (someone committed on top) or theta/ has
# uncommitted changes: then it waits holding the lock, as before.
PARK_OK=0 PARK_BASE= PARK_TIP= PARK_BRANCHES= PARKED_NOW= REGATE= REGATE_FAIL=
park() {
  [ "$PARK_OK" = 1 ] && [ -n "$CI_PID" ] || return 0
  [ "$(git -C "$CODE" rev-parse HEAD)" = "$PARK_TIP" ] && [ ! -f "$CODE/.git/MERGE_HEAD" ] || return 0
  [ -z "$(git -C "$CODE" status --porcelain --untracked-files=no -- theta)" ] || return 0
  git -C "$CODE" reset -q --keep "$PARK_BASE" >>"$LOG" 2>&1 || return 0
  printf 'pid=%s\nbase=%s\ntip=%s\nbranches=%s\nlog=%s\ntime=%s\nresume=0\n' $$ "$PARK_BASE" "$PARK_TIP" "$PARK_BRANCHES" "$LOG" "$(date '+%F %T')" >"$PARKED"
  PARKED_NOW=1
  release_integrate_lock
  note "PARK  integrate lock released for the public CI wait: docs-only branches that touch none of this train's files may merge meanwhile"
}
docs_only_disjoint() { # FILES TRAIN_FILES (theta-relative, one per line): 0 = every file is docs-tier and not in TRAIN_FILES
  local f
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    [ "$(tier_of "$f")" = docs ] || return 1
    printf '%s\n' "$2" | grep -qxF "$f" && return 1
  done <<< "$1"
  return 0
}
unpark() { # CI_RC
  [ -n "$PARKED_NOW" ] || return 0
  echo "resume=1" >>"$PARKED"
  take_integrate_lock
  local now moved train_files how
  now=$(git -C "$CODE" rev-parse HEAD)
  if [ "$now" = "$PARK_BASE" ]; then
    if git -C "$CODE" reset -q --keep "$PARK_TIP" >>"$LOG" 2>&1; then how=same; else how=regate; fi
  else
    moved=$(git -C "$CODE" diff --name-only "$PARK_BASE" "$now" -- theta | sed 's|^theta/||')
    train_files=$(git -C "$CODE" diff --name-only "$PARK_BASE" "$PARK_TIP" -- theta | sed 's|^theta/||')
    how=regate
    case $1 in 0|3)
      if docs_only_disjoint "$moved" "$train_files" && git -C "$CODE" reset -q --keep "$PARK_TIP" >>"$LOG" 2>&1; then
        if git -C "$CODE" merge -q --no-ff "$now" -m "theta: merge main into the train (docs-only commits that landed during its CI; not re-gated)" >>"$LOG" 2>&1; then
          how=merged
        else
          git -C "$CODE" merge --abort >>"$LOG" 2>&1 || true
          git -C "$CODE" reset -q --keep "$now" >>"$LOG" 2>&1 || true
        fi
      fi ;;
    esac
  fi
  rm -f "$PARKED"; PARKED_NOW=
  git -C "$CODE" merge-base --is-ancestor origin/main HEAD 2>/dev/null && verified=$(git -C "$CODE" rev-parse origin/main)
  case $how in
    same) note "PARK  resumed: main did not move" ;;
    merged) note "PARK  resumed: docs-only commits landed meanwhile ($(git -C "$CODE" rev-parse --short "$PARK_BASE")..$(git -C "$CODE" rev-parse --short "$now")); merged into the tested train without re-gating" ;;
    regate) REGATE=1 ;;
  esac
}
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
# The unsafe heavy checks (Miri, ASan, Kani's light harnesses: up to two hours) run once per content: a pass records
# a hash in $UNSAFE_CACHE (one per line), and a later run with the same hash skips them ("cached pass"). The hash
# covers the changed modules' names (what --changed checks), the content of every module with unsafe sites
# (check_unsafe.py files), the check scripts and manifests, Cargo.lock, rust-toolchain.toml and the toolchains
# (stable, nightly for Miri, cargo-kani). INTEGRATE_UNSAFE_CACHE=off always runs them.
UNSAFE_CACHE=${INTEGRATE_UNSAFE_CACHE:-$CODE/.theta-unsafe-cache}
unsafe_modules() { snake scripts/check_unsafe.py modules --base origin/main; }
unsafe_files() { snake scripts/check_unsafe.py files; }
unsafe_tools() { rustc -V 2>&1; rustup run nightly rustc -V 2>&1; cargo kani --version 2>&1; }
unsafe_hash() { # CHANGED-MODULES: run in $THETA
  local f
  { echo "changed: $1"; echo "checks: --changed"
    for f in $(unsafe_files | sort) scripts/unsafe-checks.sh scripts/check_unsafe.py scripts/kani_plan.py \
        safety/unsafe_sites.toml safety/kani_harnesses.toml Cargo.lock rust-toolchain.toml; do
      [ -f "$f" ] && { echo "== $f"; cat "$f"; }
    done
    unsafe_tools
  } | shasum -a 256 | cut -c1-16
}
unsafe_heavy_run() { # CHANGED-MODULES
  wait_bench
  scripts/unsafe-checks.sh --changed origin/main >>"$LOG" 2>&1 || { gate_fail "unsafe heavy checks: Miri / ASan / Kani on $1 (see log)"; return 1; }
  gate_pass "unsafe heavy checks (Miri, ASan, Kani where installed): $1"
}
unsafe_heavy() {
  step "unsafe heavy checks"
  local umods h; umods=$(unsafe_modules | tr '\n' ' ' | sed 's/ $//')
  if [ -z "$umods" ]; then gate_pass "unsafe heavy checks: no module with unsafe sites changed"; return 0; fi
  if [ "${INTEGRATE_UNSAFE_CACHE:-}" = off ]; then unsafe_heavy_run "$umods"; return; fi
  h=$(unsafe_hash "$umods")
  if grep -qx "$h" "$UNSAFE_CACHE" 2>/dev/null; then gate_pass "unsafe heavy: cached pass for $h ($umods)"; return 0; fi
  unsafe_heavy_run "$umods" || return 1
  echo "$h" >>"$UNSAFE_CACHE"
  echo "unsafe heavy: recorded the pass of $h in $UNSAFE_CACHE" >>"$LOG"
}
# INTEGRATE_FAKE_GATES=1 (scripted tests of the train machinery in a scratch repository only: refused for the real
# ~/Code): every local gate passes after INTEGRATE_FAKE_SLEEP seconds (default 1); INTEGRATE_CI_CMD stands in for
# ci-branch.sh.
if [ "${INTEGRATE_FAKE_GATES:-0}" = 1 ]; then
  [ "$CODE" != "$HOME/Code" ] || { echo "INTEGRATE_FAKE_GATES is for scratch repositories only" >&2; exit 2; }
  # INTEGRATE_FAKE_FAIL=BRANCH: the fake check_arch fails while BRANCH is merged into HEAD.
  fake_gate() {
    step "$1 (fake)"; sleep "${INTEGRATE_FAKE_SLEEP:-1}"
    if [ "$1" = check_arch ] && [ -n "${INTEGRATE_FAKE_FAIL:-}" ] && git -C "$CODE" merge-base --is-ancestor "$INTEGRATE_FAKE_FAIL" HEAD 2>/dev/null; then
      gate_fail "$1 (fake, $INTEGRATE_FAKE_FAIL merged)"; return 1
    fi
    gate_pass "$1 (fake)"
  }
  for g in check_arch build_bins check_docs app_types affected stale_paths app_smoke unsafe_heavy_run theta_check suite server_tests; do
    eval "$g() { fake_gate $g; }"
  done
  # The unsafe heavy cache runs for real over fakes: every crates/ file that says "unsafe" counts as changed and as a
  # module with unsafe sites; no toolchain in the hash.
  unsafe_modules() { git grep -l unsafe -- crates; }
  unsafe_files() { git grep -l unsafe -- crates; }
  unsafe_tools() { echo fake; }
fi
gates() { # TIER [nightly]
  GATE_FAIL=
  cd "$THETA"
  prune_tmp
  echo "== gates, tier $1, on $(git rev-parse --short HEAD)" >>"$LOG"
  local rc=0
  check_arch || rc=1
  if [ $rc = 0 ]; then
    case $1 in
      docs) ;;
      scripts) syntax_check || rc=1 ;;
      web) syntax_check && app_types && build_bins && stale_paths && app_smoke all || rc=1 ;;
      full-local) build_bins && check_docs && suite && stale_paths && theta_check \
              && app_smoke "$([ "${2:-}" = nightly ] && echo all)" && unsafe_heavy || rc=1 ;;
      # theta-check is not run here: the public CI runs it (the owner 2026-12-20: no test twice).
      code|full) ci_start "$1"
            syntax_check && build_bins && check_docs && affected && stale_paths && app_smoke && unsafe_heavy && ci_wait || rc=1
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

# ------------------------------------------------------------------ main's own CI
# Merge trains wait only for CI's core jobs; main's push runs the rest (the Windows, macOS arm64 and Linux arm64 suites, the gpu, setup and
# perf jobs, satellites, x86-64-v3), the nightly schedule everything (Intel macOS, Miri / ASan on every unsafe module). Every run warns at its start, and again
# in its summary, when main's latest finished CI run failed, naming the jobs and the run: agents fix it or report it
# (docs/agents.md section 9). Never blocks.
# Both main's latest finished push run and its latest nightly (schedule) run are checked.
MAIN_CI_WARN=
main_ci_check() {
  [ "${INTEGRATE_MAIN_CI:-on}" != off ] && [ "${INTEGRATE_FAKE_GATES:-0}" != 1 ] && command -v gh >/dev/null || return 0
  local run failed ev w
  for ev in push schedule; do
    run=$(gh run list -R kkhuong/theta --workflow ci.yml --branch main --event $ev --limit 10 --json databaseId,status,conclusion,headSha \
      -q '[.[] | select(.status == "completed" and (.conclusion == "success" or .conclusion == "failure"))][0] | "\(.databaseId) \(.conclusion) \(.headSha[0:7])"' 2>/dev/null) || continue
    set -- $run
    [ "${2:-}" = failure ] || continue
    failed=$(gh run view "$1" -R kkhuong/theta --json jobs -q '[.jobs[] | select(.conclusion == "failure" or .conclusion == "timed_out") | .name] | join(", ")' 2>/dev/null)
    w="main's latest $([ $ev = push ] && echo push || echo nightly) CI run failed (mirror commit $3, https://github.com/kkhuong/theta/actions/runs/$1): ${failed:-see the run}. Fix it or report it (docs/agents.md section 9)"
    echo "WARNING: $w" >&2
    MAIN_CI_WARN="${MAIN_CI_WARN:+$MAIN_CI_WARN; }$w"
  done
}
case $mode in train|queue|gates|nightly) main_ci_check ;; esac
main_ci_note() { [ -z "$MAIN_CI_WARN" ] || summary+=("WARN  $MAIN_CI_WARN"); }

# A docs or scripts train's push skips main's CI as well (the owner 2026-12-20: "doc-only merges skip CI entirely"):
# `[skip ci]` goes into the last merge's message, the head commit of the push (GitHub skips push-triggered runs
# for it). Only when this run made that commit (HEAD is the round's last merge) and the mirror's main already has
# everything else of theta/ (otherwise the push would also carry other, gated commits whose CI must run). Amended
# with --only, so nothing another agent staged in ~/Code is swept in.
mark_skip_ci() { # LAST_MERGE
  [ "$(git rev-parse HEAD)" = "$1" ] || return 0
  if git remote get-url "$MIRROR" >/dev/null 2>&1; then
    git fetch -q "$MIRROR" main >>"$LOG" 2>&1 || return 0
    [ "$(git rev-parse -q --verify "refs/remotes/$MIRROR/main^{tree}" 2>/dev/null)" = "$(git rev-parse origin/main:theta 2>/dev/null)" ] || return 0
  fi
  git commit -q --amend --only --no-verify -m "$(git log -1 --format=%B HEAD)" -m "[skip ci]" >>"$LOG" 2>&1 || return 0
  note "PASS  main's CI skipped for this push ([skip ci] in $(git rev-parse --short HEAD))"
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
  main_ci_note; printf '%s\n' ${summary[@]+"${summary[@]}"}; echo "nightly $res on $head; $NIGHTLY_FILE; log: $LOG"
  exit $rc
fi

# ------------------------------------------------------------------ gates only
if [ $mode = gates ]; then
  classify origin/main HEAD
  echo "tier $TIER: $TIER_WHY" | tee -a "$LOG"
  if ! gates $TIER; then
    [ -f "$PENDING" ] || [ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] \
      || pending_write "$(git rev-parse origin/main)" "$(git rev-parse HEAD)" "main (--gates-only)" "$GATE_FAIL"
    main_ci_note; printf '%s\n' ${summary[@]+"${summary[@]}"}; echo "log: $LOG" >&2; exit 1
  fi
  [ ! -f "$PENDING" ] || { rm -f "$PENDING"; note "PASS  the pending unverified merge is verified now ($PENDING removed)"; }
  if [ $push = 1 ]; then
    step "push"; pre_ci_guard || exit 1; git push origin main >>"$LOG" 2>&1 || { note "FAIL  push"; exit 1; }; note "PASS  pushed $(git rev-parse --short HEAD)"
    mirror_push
  fi
  main_ci_note; printf '%s\n' ${summary[@]+"${summary[@]}"}; echo "log: $LOG"; exit 0
fi

# ------------------------------------------------------------------ the train
pending_refuse "a merge train (queued branches stay queued)"
tier_self_test || { SELF_TEST_OK=0; note "FAIL  tier self-test (integrate.sh --self-test): every gate at tier full"; }
mine=("${branches[@]}")
train=()
add_branch() { local b; for b in ${train[@]+"${train[@]}"}; do [ "$b" = "$1" ] && return 0; done; train+=("$1"); }
outcome_of() { awk -F'\t' -v b="$1" -v t="$qtime" '$2 == b && $1 >= t' "$DONE" 2>/dev/null | tail -1; }
# select_train: this run's branches (--train) and the queue (--push). While another train is parked (Parking, above),
# only docs-tier branches that change none of its files go; the rest go back into the queue (a --train run whose
# own branches do not qualify waits: WAIT_PARK).
WAIT_PARK=
select_train() {
  local b drained=() keep=() held=() pfiles bfiles mb
  train=(); WAIT_PARK=
  if [ $push = 1 ]; then while IFS= read -r b; do [ -n "$b" ] && drained+=("$b"); done < <(drain_queue); fi
  if ! parked_alive; then
    if [ $mode = train ]; then for b in "${mine[@]}"; do add_branch "$b"; done; fi
    for b in ${drained[@]+"${drained[@]}"}; do add_branch "$b"; done
    return 0
  fi
  pfiles=$(git diff --name-only "$(parked_get base)" "$(parked_get tip)" -- theta | sed 's|^theta/||')
  eligible() {
    git rev-parse -q --verify "refs/heads/$1" >/dev/null || return 0   # missing: recorded as such by the train
    mb=$(git merge-base HEAD "$1" 2>/dev/null) || return 1
    bfiles=$(git diff --name-only "$mb" "$1" -- theta | sed 's|^theta/||')
    docs_only_disjoint "$bfiles" "$pfiles"
  }
  if [ $mode = train ]; then
    for b in "${mine[@]}"; do eligible "$b" || WAIT_PARK=1; done
    if [ -n "$WAIT_PARK" ]; then requeue ${drained[@]+"${drained[@]}"}; echo "   a train is parked in its CI wait ($(parked_get branches)); waiting for it: ${mine[*]} is not docs-only or touches its files" >&2; return 0; fi
    for b in "${mine[@]}"; do add_branch "$b"; done
  fi
  for b in ${drained[@]+"${drained[@]}"}; do if eligible "$b"; then keep+=("$b"); else held+=("$b"); fi; done
  requeue ${held[@]+"${held[@]}"}
  for b in ${keep[@]+"${keep[@]}"}; do add_branch "$b"; done
  [ ${#held[@]} = 0 ] || echo "   a train is parked in its CI wait ($(parked_get branches)); queued until it finishes: ${held[*]}" >&2
  [ ${#train[@]} = 0 ] || echo "   a train is parked in its CI wait ($(parked_get branches)); docs-only, touching none of its files, going ahead: ${train[*]}"
}
select_train
while [ ${#train[@]} = 0 ]; do
  if [ $mode = queue ]; then
    # --queue: another run took the branch. Report its outcome once it has one (a parked train holds its branches
    # while the lock is free: keep waiting for it).
    all=1; for b in "${mine[@]}"; do [ -n "$(outcome_of "$b")" ] || all=0; done
    if [ $all = 1 ] || ! parked_alive; then
      rc=0
      for b in "${mine[@]}"; do
        line=$(outcome_of "$b"); [ -n "$line" ] || line=$(awk -F'\t' -v b="$b" '$2 == b' "$DONE" 2>/dev/null | tail -1)
        echo "$b: ${line:-no outcome recorded}" | tr '\t' ' '
        case "$(echo "$line" | cut -f3)" in "merged, pushed"*|"up to date"*) ;; *) rc=1 ;; esac
      done
      exit $rc
    fi
  elif [ -z "$WAIT_PARK" ]; then
    exit 0
  fi
  release_integrate_lock; sleep "${INTEGRATE_POLL:-20}"; take_integrate_lock; select_train
done

[ -z "$(git status --porcelain --untracked-files=no -- theta)" ] || { echo "theta/ has uncommitted changes in $CODE" >&2; exit 1; }
start=$(git rev-parse HEAD)
# The last commit whose gates passed: what origin/main has (commits on local main that are not pushed yet, e.g. a
# merge an older integrate.sh left after a failed gate, count as unverified until this run's gates pass on them).
verified=$(git rev-parse origin/main)
git merge-base --is-ancestor "$verified" HEAD || verified=$start
train_exit() { # a run that ends (or is killed) with unverified merges on local main records them
  set +e
  if [ -n "$PARKED_NOW" ]; then   # killed while parked: local main holds none of its merges; the branches go back
    requeue $PARK_BRANCHES; rm -f "$PARKED"; PARKED_NOW=; ci_abort; return 0
  fi
  local head; head=$(git -C "$CODE" rev-parse HEAD 2>/dev/null) || return 0
  [ -f "$CODE/.git/MERGE_HEAD" ] && git -C "$CODE" merge --abort >/dev/null 2>&1
  [ "$head" = "$verified" ] || [ -f "$PENDING" ] || pending_write "$verified" "$head" "${train[*]}" "${GATE_FAIL:-run ended before its gates passed}"
}
trap 'train_exit; cleanup' EXIT
trap 'exit 130' INT TERM
echo "train: ${train[*]} (log $LOG)"
pending=("${train[@]}")
# Docs first (2026-12-20): in a train that mixes docs-only branches (every file docs-tier) with others, the docs-only
# ones go as a round of their own first: merged, check-arch, pushed at once ([skip ci]); then the rest as usual. They
# never wait for the other branches' CI.
after_docs=()
if [ $push = 1 ] && ! parked_alive; then
  docs_first=(); rest=()
  for b in "${train[@]}"; do
    files=
    if git rev-parse -q --verify "refs/heads/$b" >/dev/null && mb=$(git merge-base HEAD "$b" 2>/dev/null); then
      files=$(git diff --name-only "$mb" "$b" -- theta | sed 's|^theta/||')
    fi
    if [ -n "$files" ] && docs_only_disjoint "$files" ""; then docs_first+=("$b"); else rest+=("$b"); fi
  done
  if [ ${#docs_first[@]} -gt 0 ] && [ ${#rest[@]} -gt 0 ]; then
    pending=("${docs_first[@]}"); after_docs=("${rest[@]}")
    echo "docs first: ${docs_first[*]}; then: ${rest[*]}" | tee -a "$LOG"
  fi
fi
push_docs_round() { # pushes the docs-first round now and records it
  step "push (docs first)"
  pre_ci_train
  if git push origin main >>"$LOG" 2>&1; then
    note "PASS  pushed $(git rev-parse --short HEAD) (the docs-only branches first: ${round[*]})"
    mirror_push
    for b in "${round[@]}"; do record "$b" "merged, pushed" "$(git rev-parse --short HEAD)"; done
  else
    note "FAIL  push (docs first): kept for the final push"; merged_ok+=("${round[@]}")
  fi
}
merged_ok=()      # branches in the passing result
deferred=()       # clean against main, conflicting with an earlier branch of this train: queued again
blamed_first=     # the gate of the last failure blamed on the first branch of a round (main may be at fault)
main_bad=
while [ ${#pending[@]} -gt 0 ] || [ ${#after_docs[@]} -gt 0 ]; do
  if [ ${#pending[@]} = 0 ]; then pending=("${after_docs[@]}"); after_docs=(); fi
  round=(); shas=("$(git rev-parse HEAD)")
  for b in "${pending[@]}"; do
    step "merge $b"
    if ! git rev-parse -q --verify "refs/heads/$b" >/dev/null; then record "$b" "missing (no such branch)"; continue; fi
    if git merge-base --is-ancestor "$b" HEAD; then record "$b" "up to date (nothing to merge)"; continue; fi
    # Against main as it was before this round first (git merge-tree: no checkout touched): a conflict there is the
    # branch's own, dropped as before.
    if ! git merge-tree --write-tree --quiet "${shas[0]}" "$b" >/dev/null 2>&1; then
      record "$b" "conflict (skipped; merge main into it and queue again)"; continue
    fi
    if git merge --no-ff "$b" -m "theta: merge $b" >>"$LOG" 2>&1; then
      round+=("$b"); shas+=("$(git rev-parse HEAD)"); echo "   merged $b ($(git rev-parse --short HEAD))"
    else
      cfiles=$(git diff --name-only --diff-filter=U 2>/dev/null); printf '%s\n' "$cfiles" >>"$LOG"
      git merge --abort >>"$LOG" 2>&1 || git reset -q --merge >>"$LOG" 2>&1 || true
      if [ $push = 1 ]; then
        # Clean against main, so it conflicts only with a branch merged before it in this round (2026-12-20: seven
        # branches were dropped that way in one train): back into the queue for the next train, whose waiter keeps
        # waiting. Not recorded as an outcome. (A conflict in the generated CLI goldens or docs/operations.md is
        # deferred too: regenerating them needs a build and a re-record of every golden_cli case, which could hide
        # a real change; the next train merges it on the new main or drops it with "merge main into it".)
        with=
        for r in ${round[@]+"${round[@]}"}; do
          rf=$(git diff --name-only "$(git merge-base "${shas[0]}" "$r")" "$r" 2>/dev/null)
          while IFS= read -r f; do [ -n "$f" ] && printf '%s\n' "$rf" | grep -qxF "$f" && { with="$with $r"; break; }; done <<< "$cfiles"
        done
        requeue "$b"; deferred+=("$b")
        echo "   deferred: $b conflicts with${with:- an earlier branch} in this batch ($(echo $cfiles | sed 's|theta/||g')); queued for the next train" | tee -a "$LOG"
        note "DEFER $b: conflicts with${with:- an earlier branch} in this batch; queued again for the next train"
      else
        record "$b" "conflict (skipped; merge main into it and queue again)"
      fi
    fi
  done
  pending=()
  [ ${#round[@]} -gt 0 ] || continue
  k=${#round[@]}
  if [ -n "$REGATE_FAIL" ]; then
    # Merged again on a main that moved during a parked CI wait that failed: straight to the bisect.
    GATE_FAIL=$REGATE_FAIL; REGATE_FAIL=
    echo "bisecting at once: its CI failed before main moved (${GATE_FAIL})" | tee -a "$LOG"
  else
    classify origin/main HEAD
    echo "tier $TIER: $TIER_WHY" | tee -a "$LOG"
    PARK_OK=$push; PARK_BASE=${shas[0]}; PARK_TIP=$(git rev-parse HEAD); PARK_BRANCHES="${round[*]}"
    ok=0; gates $TIER || ok=1; PARK_OK=0
    if [ -n "$REGATE" ]; then REGATE=; pending=("${round[@]}"); continue; fi
    if [ $ok = 0 ]; then
      case $TIER in docs|scripts) [ $push = 0 ] || mark_skip_ci "${shas[${#shas[@]}-1]}" ;; esac
      if [ ${#after_docs[@]} -gt 0 ]; then push_docs_round; verified=$(git rev-parse HEAD); continue; fi
      merged_ok+=("${round[@]}"); verified=$(git rev-parse HEAD); break
    fi
  fi
  # Bisect for the first failing prefix: prefix lo passes (lo = 0: the round's base), prefix hi fails.
  # A failed local gate (check-arch, the build, affected tests, app smoke, ...; not the public CI) is hunted with the
  # local gates alone (the owner 2026-12-20: 2026-12-20 a check-arch failure cost three 50-minute CI runs of prefixes):
  # the prefixes then pass no CI, so none counts as verified; once the failing branch is found, the rest of the round
  # is merged again from its base and gated whole, CI included.
  local_bisect=
  case "$GATE_FAIL" in "public CI"*) ;; *) [ "${INTEGRATE_CI:-on}" = off ] || local_bisect=1 ;; esac
  lo=0; hi=$k; fails=(); fails[$k]=$GATE_FAIL
  while [ $((hi - lo)) -gt 1 ]; do
    mid=$(( (lo + hi) / 2 ))
    echo "bisect: gating the first $mid of: ${round[*]}${local_bisect:+ (local gates only)}" | tee -a "$LOG"
    git reset -q --keep "${shas[$mid]}"
    classify origin/main HEAD
    echo "tier $TIER: $TIER_WHY" | tee -a "$LOG"
    BISECT_LOCAL=$local_bisect
    if gates $TIER; then lo=$mid; else hi=$mid; fails[$mid]=$GATE_FAIL; fi
    BISECT_LOCAL=
  done
  bad=${round[$((hi - 1))]}
  git reset -q --keep "${shas[$lo]}"; [ $lo = 0 ] || [ -n "$local_bisect" ] || verified=${shas[$lo]}   # prefix 0 is the round's base: verified only if it was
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
    for b in "${round[@]:$((hi - 1))}" ${after_docs[@]+"${after_docs[@]}"}; do record "$b" "not merged: main itself fails ($main_bad)"; done
    break
  fi
  if [ -n "$local_bisect" ]; then
    git reset -q --keep "${shas[0]}"
    record "$bad" "gate failed: ${fails[$hi]} (left unmerged)"
    pending=()
    for b in "${round[@]}"; do [ "$b" = "$bad" ] || pending+=("$b"); done
    [ ${#pending[@]} = 0 ] || echo "merging again without $bad, gated whole: ${pending[*]}" | tee -a "$LOG"
    continue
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
  pre_ci_train
  if git push origin main >>"$LOG" 2>&1; then pushed=1; note "PASS  pushed $result"; mirror_push; else note "FAIL  push (the merges stay on local main)"; fi
fi
for b in ${merged_ok[@]+"${merged_ok[@]}"}; do
  if [ -n "$pushed" ]; then record "$b" "merged, pushed" "$result"
  elif [ $push = 1 ]; then record "$b" "merged, push failed" "$result"
  else record "$b" "merged (not pushed: no --push)" "$result"; fi
done

main_ci_note; printf '%s\n' ${summary[@]+"${summary[@]}"}
echo "branches:"; printf '  %s\n' ${outcome_lines[@]+"${outcome_lines[@]}"}
echo "main: $result; log: $LOG"
# A --queue caller whose own branch was deferred keeps waiting for its outcome (the next train): this copy runs again
# as a waiter that does not queue the branch a second time.
mine_deferred=()
for b in "${mine[@]}"; do for d in ${deferred[@]+"${deferred[@]}"}; do [ "$b" = "$d" ] && mine_deferred+=("$b"); done; done
if [ ${#mine_deferred[@]} -gt 0 ] && [ $mode = queue ]; then
  echo "deferred to the next train: ${mine_deferred[*]}; waiting for its outcome"
  trap - EXIT; release_integrate_lock
  INTEGRATE_REQUEUED=1 THETA_INTEGRATE_COPY=$SELF_COPY exec bash "$SELF_COPY" --queue "${mine_deferred[@]}"
fi
# Exit 0 when every branch the caller named went in (or had nothing to merge).
rc=0
for b in "${mine[@]}"; do
  line=$(awk -F'\t' -v b="$b" '$2 == b' "$DONE" 2>/dev/null | tail -1)
  case "$(echo "$line" | cut -f3)" in merged*|"up to date"*) ;; *) rc=1 ;; esac
done
[ -z "$pushed" ] && [ $push = 1 ] && [ "$(git rev-parse HEAD)" != "$start" ] && rc=1
exit $rc
