#!/bin/bash
# The order of the GPU merge of 2026-12-24, as rehearsed (../README.md, "Second rehearsal"): every branch below merged into the
# current branch, conflicts resolved by the scripts beside this one, one merge commit each. Run it in a scratch worktree on the
# train's tree, then read every merge commit's diff. It pushes nothing and stops at the first thing it does not know.
#   results/no_wgsl_2026-12-24/merge/merge_all.sh [LAST_STEP]     LAST_STEP: wgsl bounds speed cuda icm (default: cuda; icm: 3-way
# tournament payoffs too)
set -euo pipefail
HERE=$(mktemp -d); cp "$(cd "$(dirname "$0")" && pwd)"/*.mjs "$HERE/"
cd "$(git rev-parse --show-toplevel)/theta"
MAC=results/mac_no_wgsl_2026-12-24/merge/resolve.mjs
LAST=${1:-cuda}
start() { echo "== $1"; git merge --no-ff --no-commit "$1" | grep '^CONFLICT' || true; }
done_with() { # step message
  git add -A .
  if git diff --cached -G'^(<<<<<<<|>>>>>>>) ' --name-only | grep -q .; then git diff --cached -G'^(<<<<<<<|>>>>>>>) ' --name-only; echo "conflicts left"; exit 1; fi
  git commit -q -m "theta: merge $2"
  if [ "$LAST" = "$1" ]; then exit 0; fi
}

start "${WGSL:-origin/theta-no-wgsl}"
node "$MAC"; node "$HERE/resolve.mjs"
sed -i 's/base64 (over 130 KB)/base64 (over 256 KB)/' scripts/gpu-cloud/runpod.sh # the limit beside it is the train's
done_with wgsl "theta-no-wgsl"

start "${BOUNDS:-origin/theta-preflop-kernel-bounds}"
node "$HERE/pick.mjs" crates/theta-cli/tests/golden/ops_json.txt=t # to be recorded again
node "$HERE/resolve_bounds.mjs"; node "$MAC"
done_with bounds "theta-preflop-kernel-bounds (with theta-fgs-gpu)"

start "${SPEED:-origin/theta-gpu-speed-1224}"
node "$HERE/resolve_speed.mjs"
done_with speed "theta-gpu-speed-1224"

start "${CUDA:-origin/theta-cuda-bunching-low-memory}" # its test is in theta-no-wgsl already: the write-up
done_with cuda "theta-cuda-bunching-low-memory"

start "${ICM:-82733e9df}" # theta-3way-icm-gpu without its tip (a git bundle). Not theta-3way-icm-bunching: it brings theta-bunching-default
node "$HERE/resolve_3way_icm.mjs"
done_with icm "theta-3way-icm-gpu"
