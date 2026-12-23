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
# scripts/ci-branch.sh calls pre-ci.sh with the REF it was given, after reading its arguments, and refuses when it fails
# (until 2026-12-22 the call sat above the #! line, before CODE and REF were set: "/theta/scripts/pre-ci.sh: No such
# file", every run refused). A stub pre-ci.sh in a fake INTEGRATE_CODE records its arguments and fails.
[ "$(head -1 "$THETA/scripts/ci-branch.sh")" = "#!/bin/bash" ] || { echo "FAIL  ci-branch.sh does not start with #!/bin/bash"; fail=1; }
fake=$(mktemp -d "${TMPDIR:-/tmp}/theta-test-pre-ci.XXXXXX")
mkdir -p "$fake/theta/scripts"
printf '#!/bin/bash\necho "$@" > "%s/args"\nexit 1\n' "$fake" > "$fake/theta/scripts/pre-ci.sh"; chmod +x "$fake/theta/scripts/pre-ci.sh"
INTEGRATE_CODE=$fake bash "$THETA/scripts/ci-branch.sh" some-ref --name x >/dev/null 2>&1; crc=$?
[ $crc = 1 ] || { echo "FAIL  ci-branch.sh exited $crc when pre-ci.sh failed (1 expected)"; fail=1; }
grep -q -- '--ref some-ref' "$fake/args" 2>/dev/null || { echo "FAIL  ci-branch.sh did not run pre-ci.sh --ref some-ref ($(cat "$fake/args" 2>/dev/null))"; fail=1; }
rm -rf "$fake"
[ $fail = 0 ] && echo "ok    ci-branch.sh runs pre-ci.sh on its REF and stops when it fails"
[ $fail = 0 ] && echo "ok    pre-ci.sh --ref ${ref:0:7} passes on a clean commit and cleans up"
exit $fail
