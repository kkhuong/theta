#!/bin/bash
# Run the public CI (github.com/kkhuong/theta, .github/workflows/ci.yml) on a branch or commit of the monorepo, and
# wait for it: the heavy gate of scripts/integrate.sh (the owner 2026-12-18: CI runs the full suites on Linux x86_64 and
# aarch64, macOS and Windows, so the Mac does not).
#
#   scripts/ci-branch.sh REF [--name NAME] [--prefix PREFIX] [--timeout MINUTES] [--keep]
#
# 0. scripts/pre-ci.sh on REF (the cheap CI checks); a failure refuses the push (exit 1; PRE_CI_SKIP="reason" overrides, logged);
# 1. `git subtree split --prefix=theta REF` in ~/Code (theta/ of REF as the mirror's history);
# 2. scripts/secret-scan.sh on the commits the mirror's main does not have (nothing is published if it finds one);
# 3. pushes the split to the mirror (remote mirror-theta) as branch `ci/NAME` (default: the split's short hash);
#    ci.yml runs on pushes to `ci/**` (the per-push jobs: the sharded suite on every OS but Intel macOS, lint,
#    theta-check, x86-v3, gpu, setup). A NAME starting `train-` (integrate.sh's code tier) runs only the core jobs:
#    the suite on Linux x86_64, lint, theta-check, windows-first (the owner 2026-12-20: core CI before the merge, the
#    other platforms on main's push after it); `page-` only the app's tests, what reads the docs, and lint; integrate.sh's full
#    tier uses `full-<sha>` (all of them). `--name auto`: the one that REF's change against origin/main needs
#    (scripts/integrate.sh --ci-kind), as KIND-<sha>;
# 4. waits read-only (`gh run list` / `gh run view -R kkhuong/theta`) for the run of exactly that commit, prints each
#    job's result, and deletes the `ci/NAME` branch afterwards (the run stays listed) unless --keep.
# --prefix gpu pushes `gpu/NAME` instead, which runs only gpu.yml (the portable GPU kernel on software adapters, a few
# minutes): for iterating on that kernel without the whole CI. --prefix setup pushes `setup/NAME`, which runs only
# setup.yml (scripts/setup.sh and setup.ps1 in containers and on the runners, plus the gpu-cubecl feature's build cost).
# --prefix perf pushes `perf/NAME`, which runs only perf.yml (the speed-regression check on four OSes, ~10 minutes).
# --prefix kani pushes `kani/NAME`, which runs only kani.yml (every Kani proof of the unsafe code, ~5 minutes).
#
# Exit 0: the run succeeded (skipped jobs are fine), or every job that failed also failed in main's latest finished
# run ("known failure on main", printed). 1: a new failure (the failing jobs are listed; logs:
# `gh run view ID -R kkhuong/theta --log-failed`). 2: usage. 3: CI unavailable (no mirror remote, no gh, the secret
# scan refused, the push failed, no run started within 10 minutes, or it did not end within the timeout, default 150
# minutes): integrate.sh then falls back to the local suite.
set -uo pipefail
CODE=${INTEGRATE_CODE:-$HOME/Code}
REPO=kkhuong/theta
MIRROR=mirror-theta
ref=; name=; prefix=ci; timeout=150; keep=0
while [ $# -gt 0 ]; do
  case $1 in
    --name) name=$2; shift ;;
    --prefix) prefix=$2; shift ;;
    --timeout) timeout=$2; shift ;;
    --keep) keep=1 ;;
    -*) sed -n '2,/^set /p' "$0" | grep '^#'; exit 2 ;;
    *) ref=$1 ;;
  esac
  shift
done
[ -n "$ref" ] || { sed -n '2,/^set /p' "$0" | grep '^#'; exit 2; }
# Every cheap CI check first (scripts/pre-ci.sh: file sizes, arch, unsafe registry, home paths, secrets): a failure here would
# fail CI too, after an hour. Exit 1 = fix the branch. Emergency override: PRE_CI_SKIP="reason" (logged).
"$CODE/theta/scripts/pre-ci.sh" --ref "$ref" --no-ops || { echo "ci-branch: refused by scripts/pre-ci.sh, nothing pushed" >&2; exit 1; }
unavailable() { echo "ci-branch: CI unavailable: $*" >&2; exit 3; }
command -v gh > /dev/null || unavailable "no gh"
git -C "$CODE" remote get-url "$MIRROR" > /dev/null 2>&1 || unavailable "no remote $MIRROR"

split=$(git -C "$CODE" subtree split -q --prefix=theta "$ref") || unavailable "git subtree split failed"
if [ "$name" = auto ]; then
  # The three dots of a branch: what REF changed since it left origin/main, not what main did meanwhile.
  base=$(git -C "$CODE" merge-base origin/main "$ref") && kind=$("$CODE/theta/scripts/integrate.sh" --ci-kind "$base" "$ref") || unavailable "scripts/integrate.sh --ci-kind failed"
  name=$kind-$(git -C "$CODE" rev-parse --short "$ref")
fi
name=${name:-$(git -C "$CODE" rev-parse --short "$split")}
git -C "$CODE" fetch -q "$MIRROR" main 2>/dev/null || true
range=$split
git -C "$CODE" rev-parse -q --verify "refs/remotes/$MIRROR/main" > /dev/null && range="refs/remotes/$MIRROR/main..$split"
"$CODE/theta/scripts/secret-scan.sh" "$range" || unavailable "scripts/secret-scan.sh refused $range"
# No home folder with a user name in what is new to the mirror (exit 1: the branch must be fixed).
if [ -x "$CODE/theta/scripts/path-scan.sh" ] && git -C "$CODE" rev-parse -q --verify "refs/remotes/$MIRROR/main" > /dev/null; then
  (cd "$CODE" && "$CODE/theta/scripts/path-scan.sh" "refs/remotes/$MIRROR/main" "$split") || { echo "ci-branch: refused, nothing pushed" >&2; exit 1; }
fi
case $prefix in ci|gpu|setup|perf|kani) ;; *) echo "ci-branch: --prefix ci, gpu, setup, perf or kani" >&2; exit 2 ;; esac
git -C "$CODE" push -q -f "$MIRROR" "$split:refs/heads/$prefix/$name" || unavailable "push to $MIRROR $prefix/$name failed"
echo "ci-branch: pushed $(git -C "$CODE" rev-parse --short "$split") as $prefix/$name; waiting for its run"
cleanup() { [ $keep = 1 ] || git -C "$CODE" push -q "$MIRROR" ":refs/heads/$prefix/$name" 2>/dev/null || true; }
trap cleanup EXIT

start=$SECONDS id=
while [ -z "$id" ]; do
  id=$(gh run list -R "$REPO" --branch "$prefix/$name" --limit 5 --json databaseId,headSha \
       -q ".[] | select(.headSha == \"$split\") | .databaseId" 2>/dev/null | head -1)
  [ -n "$id" ] && break
  [ $((SECONDS - start)) -lt 600 ] || unavailable "no run of $split within 10 minutes"
  sleep 20
done
echo "ci-branch: run $id (https://github.com/$REPO/actions/runs/$id)"
while true; do
  status=$(gh run view "$id" -R "$REPO" --json status -q .status 2>/dev/null || echo unknown)
  [ "$status" = completed ] && break
  [ $((SECONDS - start)) -lt $((timeout * 60)) ] || unavailable "run $id not finished within $timeout minutes"
  sleep 60
done
gh run view "$id" -R "$REPO" --json jobs -q '.jobs[] | "  " + (.conclusion | ascii_upcase) + "  " + .name' | sort -k2
conclusion=$(gh run view "$id" -R "$REPO" --json conclusion -q .conclusion)
echo "ci-branch: run $id $conclusion after $(( (SECONDS - start) / 60 )) min"
[ "$conclusion" = success ] && exit 0
# Only new failures block (coordinator 2026-12-18): a job that also failed in main's latest finished run is a known
# failure on main, printed, not counted. A cancelled run of main does not count as a reference. Since 2026-12-20
# main's push runs only what its train did not (the core jobs ran on the train), so the reference is the latest
# finished push run and the latest finished nightly (schedule) run together.
failed=$(gh run view "$id" -R "$REPO" --json jobs -q '.jobs[] | select(.conclusion == "failure" or .conclusion == "timed_out" or .conclusion == "cancelled") | .name')
known="" mainrun=""
for ev in push schedule; do
  r=$(gh run list -R "$REPO" --workflow ci.yml --branch main --event $ev --limit 10 --json databaseId,status,conclusion \
      -q '[.[] | select(.status == "completed" and (.conclusion == "success" or .conclusion == "failure"))][0].databaseId' 2>/dev/null)
  [ -n "$r" ] || continue
  mainrun="${mainrun:+$mainrun, }$r"
  known="$known
$(gh run view "$r" -R "$REPO" --json jobs -q '.jobs[] | select(.conclusion == "failure" or .conclusion == "timed_out") | .name' 2>/dev/null)"
done
new=""
while IFS= read -r job; do
  [ -n "$job" ] || continue
  if printf '%s\n' "$known" | grep -qxF "$job"; then echo "ci-branch: known failure on main (run $mainrun): $job"
  else new="$new$job; "; fi
done <<< "$failed"
if [ -z "$new" ] && [ -n "$failed" ]; then
  echo "ci-branch: run $id passes but for known failures on main (run $mainrun)"
  exit 0
fi
echo "ci-branch: new failures: ${new:-none listed}"
exit 1
