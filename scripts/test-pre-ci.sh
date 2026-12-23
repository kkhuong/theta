#!/bin/bash
# scripts/pre-ci.sh --ref COMMIT on a clean commit other than HEAD passes (its tree is a temporary worktree, a real git
# repository: check-arch's programs check needs one) and leaves no worktree or temporary folder behind.
#   scripts/test-pre-ci.sh        exit 0 when it holds
set -u
THETA=$(cd "$(dirname "$0")/.." && pwd); CODE=$(git -C "$THETA" rev-parse --show-toplevel)
ref=$(git -C "$CODE" rev-parse origin/main)
[ "$ref" != "$(git -C "$CODE" rev-parse HEAD)" ] || ref=$(git -C "$CODE" rev-parse HEAD~1)
before=$(git -C "$CODE" worktree list | wc -l)
out=$(bash "$THETA/scripts/pre-ci.sh" --no-ops --no-clippy --ref "$ref" 2>&1); rc=$?
fail=0
[ $rc = 0 ] || { echo "FAIL  --ref ${ref:0:7} exited $rc"; printf '%s\n' "$out" | tail -15; fail=1; }
printf '%s\n' "$out" | grep -q '^ok    arch' || { echo "FAIL  arch did not pass on --ref ${ref:0:7}"; fail=1; }
[ "$(git -C "$CODE" worktree list | wc -l)" = "$before" ] || { echo "FAIL  a worktree was left behind"; fail=1; }
[ $fail = 0 ] && echo "ok    pre-ci.sh --ref ${ref:0:7} passes on a clean commit and cleans up"
exit $fail
