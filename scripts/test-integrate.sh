#!/bin/bash
# Scenario test of scripts/integrate.sh's merge train machinery in a scratch repository (fake gates and a fake public
# CI: INTEGRATE_FAKE_GATES, INTEGRATE_CI_CMD), about 90 s, mostly the fake CI's sleeps. Runs in CI's lint job.
#   scripts/test-integrate.sh [path/to/integrate.sh]     (default: the one beside this script)
# Scenarios (Parking, in integrate.sh): 1. a code train parked in its CI wait and a docs-only train touching other
# files: the docs train lands at once, the parked train then merges main into its tested result without re-gating
# and pushes; 2. the docs train touches a file of the parked train: it waits and lands after it; 3. the parked
# train's CI fails while a docs train lands: merged again on the new main, bisected, left unmerged, nothing pending;
# 4. a parked train killed: its branch back in the queue, local main clean; 5. a failed local gate bisected without
# CI, the rest of the round gated whole once; 6. a mixed train pushes its docs-only branch first; 7. a branch that
# conflicts only with an earlier branch of its train is deferred to the next one, its waiter waiting; 8. a refusal by
# scripts/pre-ci.sh of the train result: nothing pushed, local main restored to where the run started; 9. the unsafe
# heavy checks' cache: a pass, a skip on unchanged content, a rerun after a one-byte change.
# Exit 0 when every check passes. The scratch repository is left in $TMPDIR for reading.
set -u
I=${1:-$(cd "$(dirname "$0")" && pwd)/integrate.sh}
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
S=$(mktemp -d "${TMPDIR:-/tmp}/park-test.XXXXXX")
cd "$S"; git init -q --bare -b main origin.git; git clone -q origin.git code 2>/dev/null; cd code
git checkout -q -b main 2>/dev/null
mkdir -p theta/crates/x/src theta/docs
echo 'fn a(){}' > theta/crates/x/src/lib.rs
printf 'one\n' > theta/docs/a.md; printf 'one\n' > theta/docs/shared.md
git add theta; git commit -qm init; git push -q origin main
cat > "$S/fakeci.sh" <<'EOT'
#!/bin/bash
echo "ci-branch: pushed $1"; sleep "${FAKE_CI_SECS:-15}"
echo "ci-branch: run 1 (fake)"; echo "ci-branch: run 1 ${FAKE_CI_RESULT:-success} after 0 min"
[ "${FAKE_CI_RESULT:-success}" = success ]
EOT
chmod +x "$S/fakeci.sh"
printf '#!/bin/bash\necho "$1" >> "%s/ci_runs"\nexec "%s/fakeci.sh" "$@"\n' "$S" "$S" > "$S/fakeci_count.sh"; chmod +x "$S/fakeci_count.sh"
export INTEGRATE_CODE=$S/code INTEGRATE_TARGET=$S/target INTEGRATE_FAKE_GATES=1 INTEGRATE_CI_CMD=$S/fakeci.sh \
  INTEGRATE_FAKE_SLEEP=0 INTEGRATE_POLL=1 INTEGRATE_MAIN_CI=off TMPDIR=$S
mk() { # BRANCH FILE LINE
  git branch -q "$1" main; git checkout -q "$1"; mkdir -p "$(dirname "$2")"; echo "$3" >> "$2"; git add "$2"
  git commit -qm "theta: $1"; git checkout -q main
}
wait_parked() { for i in $(seq 1 240); do [ -f "$S/code/.integrate_parked" ] && return 0; sleep 0.5; done; echo "never parked"; return 1; }
fail=0
check() { if eval "$2"; then echo "  ok   $1"; else echo "  FAIL $1"; fail=1; fi; }

echo "== scenario 1: full train parked + docs train touching other files: both land, docs first"
mk full1 theta/crates/x/src/lib.rs 'fn b(){}'
mk docs1 theta/docs/a.md two
( FAKE_CI_SECS=30 bash "$I" --queue full1 > "$S/full1.out" 2>&1; echo "rc=$?" >> "$S/full1.out" ) &
wait_parked
t0=$SECONDS
( bash "$I" --queue docs1 > "$S/docs1.out" 2>&1; echo "rc=$?" >> "$S/docs1.out" ) ; t_docs=$((SECONDS - t0)); full1_finished=$(grep -c "^rc=" "$S/full1.out")
wait
check "docs1 merged while full1 was parked (${t_docs} s, CI 30 s)" "grep -qE 'docs1 +merged, pushed' $S/docs1.out && [ $full1_finished = 0 ] && [ $t_docs -lt 25 ]"
check "full1 merged and pushed" "grep -q 'rc=0' $S/full1.out && git -C $S/code merge-base --is-ancestor full1 origin/main"
check "full1 resumed with main merged in, not re-gated" "grep -q 'merged into the tested train without re-gating' $S/full1.out && [ \$(grep -c '^   PASS  public CI' $S/full1.out) = 1 ]"
check "docs1's merge is on origin/main before full1's push" "git -C $S/code log --format=%s origin/main | grep -q 'theta: merge main into the train'"
check "no parked file, no lock, no pending left" "[ ! -e $S/code/.integrate_parked ] && [ ! -e $S/code/.integrate_lock ] && [ ! -e $S/code/.integrate_pending ]"

echo "== scenario 2: full train parked + docs train touching the same file: docs waits its turn"
mk full2 theta/crates/x/src/lib.rs 'fn c(){}'
git checkout -q full2; echo 'full2' >> theta/docs/shared.md; git commit -qam "theta: full2 doc"; git checkout -q main
git branch -q docs2 main; git checkout -q docs2; printf 'docs2 top\n' | cat - theta/docs/shared.md > x.tmp; mv x.tmp theta/docs/shared.md; git commit -qam "theta: docs2"; git checkout -q main
( bash "$I" --queue full2 > "$S/full2.out" 2>&1; echo "rc=$?" >> "$S/full2.out" ) &
wait_parked
( bash "$I" --queue docs2 > "$S/docs2.out" 2>&1; echo "rc=$?" >> "$S/docs2.out" ) &
sleep 5
check "docs2 has no outcome while full2 is parked" "! grep -q 'docs2' $S/code/.integrate_done"
wait
f2=$(awk -F'\t' '$2 == "full2" {print $1}' $S/code/.integrate_done | tail -1)
d2=$(awk -F'\t' '$2 == "docs2" {print $1 " " $3}' $S/code/.integrate_done | tail -1)
check "full2 merged first ($f2), docs2 after it ($d2)" "grep -q 'rc=0' $S/full2.out && [ -n \"$d2\" ] && [[ \"$d2\" > \"$f2\" || \"$d2\" == \"$f2\"* ]]"
echo "   docs2 outcome: $(grep 'docs2' $S/code/.integrate_done | cut -f3)"

echo "== scenario 3: full train parked, CI fails, a docs train lands meanwhile: re-merged on the new main, bisected, left unmerged"
mk full3 theta/crates/x/src/lib.rs 'fn d(){}'
mk docs3 theta/docs/a.md three
( FAKE_CI_RESULT=failure bash "$I" --queue full3 > "$S/full3.out" 2>&1; echo "rc=$?" >> "$S/full3.out" ) &
wait_parked
bash "$I" --queue docs3 > "$S/docs3.out" 2>&1
wait
check "docs3 merged" "grep -qE 'docs3 +merged, pushed' $S/docs3.out"
check "full3 left unmerged (gate failed), not pushed" "grep -q 'full3 .*gate failed' $S/full3.out && ! git -C $S/code merge-base --is-ancestor full3 origin/main"
check "local main equals origin/main, nothing pending" "[ \$(git -C $S/code rev-parse HEAD) = \$(git -C $S/code rev-parse origin/main) ] && [ ! -e $S/code/.integrate_pending ]"

echo "== scenario 4: a parked train killed: its branch goes back into the queue, local main clean"
mk full4 theta/crates/x/src/lib.rs 'fn e(){}'
FAKE_CI_SECS=60 bash "$I" --train full4 --push > "$S/full4.out" 2>&1 &
p4=$!
wait_parked; kill $p4; wait $p4 2>/dev/null
for i in $(seq 1 60); do [ -f "$S/code/.integrate_parked" ] || break; sleep 0.5; done
check "full4 requeued, parked file gone, local main at origin/main" "grep -q '^full4' $S/code/.integrate_queue && [ ! -e $S/code/.integrate_parked ] && [ \$(git -C $S/code rev-parse HEAD) = \$(git -C $S/code rev-parse origin/main) ] && [ ! -e $S/code/.integrate_pending ]"

echo "== scenario 5: four code branches, the third fails a local gate: bisected without CI, the rest gated whole once"
for b in c5a c5b c5bad c5d; do mk $b theta/crates/x/src/$b.rs "fn $b(){}"; done
: > "$S/ci_runs"
INTEGRATE_FAKE_FAIL=c5bad INTEGRATE_CI_CMD="$S/fakeci_count.sh" bash "$I" --train c5a c5b c5bad c5d --push > "$S/c5.out" 2>&1
check "c5bad left unmerged, the other three merged and pushed" "grep -qE 'c5bad +gate failed' $S/c5.out && for b in c5a c5b c5d; do git -C $S/code merge-base --is-ancestor \$b origin/main || exit 1; done"
check "CI ran once (for the rest, gated whole; check-arch failed before CI started), not per prefix ($(wc -l < "$S/ci_runs" | tr -d ' ') runs)" "[ \$(wc -l < $S/ci_runs) = 1 ]"
check "the bisect used local gates only" "grep -q 'local gates only' $S/c5.out"

echo "== scenario 6: a mixed train: the docs-only branch is pushed first, before the code branch's CI"
mk code6 theta/crates/x/src/c6.rs 'fn c6(){}'
mk docs6 theta/docs/d6.md six
bash "$I" --train code6 docs6 --push > "$S/m6.out" 2>&1
check "both merged and pushed" "git -C $S/code merge-base --is-ancestor code6 origin/main && git -C $S/code merge-base --is-ancestor docs6 origin/main"
check "docs6 pushed before code6's public CI started" "awk '/push \\(docs first\\)/ {d=NR} /public CI \\(scripts/ {c=NR} END {exit !(d && c && d < c)}' $S/m6.out"

echo "== scenario 7: two branches clean against main but conflicting with each other: the second is deferred, its waiter keeps waiting"
mk c7a theta/crates/x/src/c7.rs 'fn seven_a(){}'
mk c7b theta/crates/x/src/c7.rs 'fn seven_b(){}'
bash "$I" --queue c7a c7b > "$S/c7.out" 2>&1; echo "rc=$?" >> "$S/c7.out"
check "c7b deferred (not dropped) in the first train, naming c7a" "grep -q 'deferred: c7b conflicts with c7a in this batch' $S/c7.out"
check "c7a merged; c7b's outcome came from the next train (conflict with main now)" "git -C $S/code merge-base --is-ancestor c7a origin/main && grep -qE 'c7b +conflict' $S/c7.out"
check "c7b's first conflict was not recorded as an outcome" "[ \$(awk -F'\\t' '\$2 == \"c7b\"' $S/code/.integrate_done | wc -l) = 1 ]"

echo "== scenario 8: scripts/pre-ci.sh refuses the train result: nothing pushed, local main back where it was"
mk c8 theta/crates/x/src/c8.rs 'fn c8(){}'
printf '#!/bin/bash\necho "FAIL  arch (stub)"; exit 1\n' > "$S/prefail.sh"; chmod +x "$S/prefail.sh"
git -C $S/code fetch -q origin; sleep 3; git -C $S/code fetch -q origin   # scenario 7's waiter may still be pushing
before=$(git -C $S/code rev-parse HEAD); obefore=$(git -C $S/code rev-parse origin/main)
INTEGRATE_PRE_CI_CMD="$S/prefail.sh" bash "$I" --train c8 --push > "$S/c8.out" 2>&1; echo "rc=$?" >> "$S/c8.out"
check "refused (exit 1, pre-ci named)" "grep -q 'pre-ci refused the push' $S/c8.out || grep -q 'pre-ci.sh refused' $S/c8.out; grep -q 'rc=1' $S/c8.out"
check "local main unchanged" "[ \"\$(git -C $S/code rev-parse HEAD)\" = $before ]"
check "origin/main unchanged" "[ \"\$(git -C $S/code rev-parse origin/main)\" = $obefore ]"
check "c8 recorded as not merged, no pending file" "grep -q 'refused by pre-ci' $S/c8.out && [ ! -f $S/code/.integrate_pending ]"

echo "== scenario 9: the unsafe heavy checks run once per content: a pass, a cached skip, a rerun after a one-byte change"
git checkout -q main; git reset -q --hard origin/main
echo 'pub fn u(p: *const u8) -> u8 { unsafe { *p } }' > theta/crates/x/src/u.rs
git add theta/crates/x/src/u.rs; git commit -qm "theta: an unsafe module"; git push -q origin main
rm -f "$S/code/.theta-unsafe-cache"
bash "$I" --gates-only --tier full-local --skip-check > "$S/u1.out" 2>&1; echo "rc=$?" >> "$S/u1.out"
check "first run: the checks ran, passed and were recorded" "grep -q 'rc=0' $S/u1.out && grep -q 'PASS  unsafe_heavy_run (fake)' $S/u1.out && [ \$(wc -l < $S/code/.theta-unsafe-cache) = 1 ]"
bash "$I" --gates-only --tier full-local --skip-check > "$S/u2.out" 2>&1; echo "rc=$?" >> "$S/u2.out"
echo '// one byte' >> theta/crates/x/src/u.rs; git commit -qam "theta: change the unsafe module"; git push -q origin main
bash "$I" --gates-only --tier full-local --skip-check > "$S/u3.out" 2>&1; echo "rc=$?" >> "$S/u3.out"
check "unchanged content: cached pass, the checks not run" "grep -q 'rc=0' $S/u2.out && grep -q 'unsafe heavy: cached pass for' $S/u2.out && ! grep -q 'unsafe_heavy_run' $S/u2.out"
check "one byte changed: the checks ran again, a second hash recorded" "grep -q 'rc=0' $S/u3.out && grep -q 'PASS  unsafe_heavy_run (fake)' $S/u3.out && [ \$(sort -u $S/code/.theta-unsafe-cache | wc -l) = 2 ]"

echo "logs: $S"
exit $fail
