#!/usr/bin/env bash
# The code of a small slice of theta as a tarball for `runpod.sh ... --bundle FILE` (2026-12-23): a pod whose code the public
# mirror does not have and a patch cannot describe (this checkout is on an unmerged branch, and the one-commit download reads
# the mirror, which a cloud session cannot). The slice is the crates the preflop Monte Carlo GPU benchmark builds
# (theta-runtime, theta-cards, theta-payout, theta-postflop for CubeCL's device choice, theta-preflop with its small data files
# only: the 200 MB of tables are for other engines) with a workspace manifest of just those, the checkout's Cargo.lock (cargo prunes it) and
# scripts/gpu-cloud. Tracked files only (committed or not).
#
#   scripts/gpu-cloud/make_bundle.sh [--api] OUT.tgz
#   THETA_BUNDLE_EXAMPLES="fgs_bench fgs_gpu_bench" scripts/gpu-cloud/make_bundle.sh OUT.tgz   (default: mc_gpu_bench)
set -euo pipefail
API=0; [ "${1:-}" = --api ] && { API=1; shift; }
OUT=${1:?usage: make_bundle.sh [--api] OUT.tgz}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
cd "$THETA"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/theta"
CRATES="theta-runtime theta-cards theta-payout theta-postflop theta-preflop"
# --api: theta-api with what it is built from as well, for its operation tests of the device (tests/preflop_gpu.rs).
[ "$API" = 1 ] && CRATES="$CRATES theta-save theta-hrc theta-script theta-library theta-play theta-history theta-study theta-pio theta-ledger theta-api"
for c in $CRATES; do
  git ls-files "crates/$c" | grep -v '/tests/\|/fixtures/\|\.md$\|/data/\|/examples/\|/benches/' > "$tmp/list"
  [ "$c" = theta-preflop ] && for e in ${THETA_BUNDLE_EXAMPLES:-mc_gpu_bench}; do git ls-files "crates/theta-preflop/examples/$e.rs" >> "$tmp/list"; done
  [ "$c" = theta-api ] && git ls-files crates/theta-api/tests/preflop_gpu.rs >> "$tmp/list"
  # Tests inside src/ that are modules of the crate, and the small data files the sources include. A big file (tables,
  # abstractions, HRC's data; bunch2.tbn, which only the bunching tables read) is an empty stand-in, so the include compiles:
  # the Monte Carlo engine reads none of them.
  git ls-files "crates/$c" | grep '/src/.*/tests/' >> "$tmp/list" || true
  git ls-files "crates/$c/data" "crates/$c/src" | { grep '/data/' || true; } | while read -r f; do
    if [ "$(wc -c < "$f")" -lt 1000000 ] && [ "${f%/abstractions/*}" = "$f" ]; then echo "$f"; else
      mkdir -p "$tmp/theta/$(dirname "$f")"; : > "$tmp/theta/$f"
    fi
  done >> "$tmp/list"
  sort -u "$tmp/list" | tar -cf - -T - | tar -xf - -C "$tmp/theta"
done
# The root files the crates read at compile time.
EXTRA="version.txt programs.toml"
[ "$API" = 1 ] && EXTRA="$EXTRA $(git ls-files re/bin | tr '\n' ' ')"
# shellcheck disable=SC2086 # a list of names without spaces
tar -cf - $EXTRA | tar -xf - -C "$tmp/theta"
# The manifests name examples the slice does not carry (and does not build): empty stand-ins, so cargo reads them.
for c in $CRATES; do
  for n in $(sed -n '/^\[\[example\]\]/{n;s/^name = "\(.*\)"/\1/p}' "crates/$c/Cargo.toml"); do
    f="$tmp/theta/crates/$c/examples/$n.rs"
    [ -e "$f" ] || { mkdir -p "$(dirname "$f")"; echo "fn main() {}" > "$f"; }
  done
done
git ls-files scripts/gpu-cloud | tar -cf - -T - | tar -xf - -C "$tmp/theta"
cp Cargo.lock "$tmp/theta/"
# The workspace of just those crates.
CRATES="$CRATES" node -e '
const fs = require("fs");
const members = process.env.CRATES.split(" ").map((c) => JSON.stringify("crates/" + c)).join(", ");
const s = fs.readFileSync("Cargo.toml", "utf8").replace(/members = \[[^\]]*\]\n/, "members = [" + members + "]\n").replace(/exclude = \[[^\]]*\]\n/, "");
fs.writeFileSync(process.argv[1] + "/Cargo.toml", s);
' "$tmp/theta"
tar -C "$tmp/theta" -czf "$OUT" .
echo "bundle: $OUT ($(wc -c < "$OUT") bytes gzip, $(tar -tzf "$OUT" | wc -l) files)"
