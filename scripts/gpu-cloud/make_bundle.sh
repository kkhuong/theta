#!/usr/bin/env bash
# The code of a small slice of theta as a tarball for `runpod.sh ... --bundle FILE` (2026-12-23): a pod whose code the public
# mirror does not have and a patch cannot describe (this checkout is on an unmerged branch, and the one-commit download reads
# the mirror, which a cloud session cannot). The slice is the crates the preflop Monte Carlo GPU benchmark builds
# (theta-runtime, theta-cards, theta-payout, theta-postflop for CubeCL's device choice, theta-preflop with its small data files
# only: the 200 MB of tables are for other engines) with a workspace manifest of just those, the checkout's Cargo.lock (cargo prunes it) and
# scripts/gpu-cloud. Tracked files only (committed or not).
#
#   scripts/gpu-cloud/make_bundle.sh OUT.tgz
#   THETA_BUNDLE_EXAMPLES="fgs_bench fgs_gpu_bench" scripts/gpu-cloud/make_bundle.sh OUT.tgz   (default: mc_gpu_bench)
set -euo pipefail
OUT=${1:?usage: make_bundle.sh OUT.tgz}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
cd "$THETA"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/theta"
for c in theta-runtime theta-cards theta-payout theta-postflop theta-preflop; do
  git ls-files "crates/$c" | grep -v '/tests/\|/fixtures/\|\.md$\|^crates/theta-preflop/data/\|^crates/theta-preflop/examples/\|/benches/' > "$tmp/list"
  [ "$c" = theta-preflop ] && for e in ${THETA_BUNDLE_EXAMPLES:-mc_gpu_bench}; do git ls-files "crates/theta-preflop/examples/$e.rs" >> "$tmp/list"; done
  tar -cf - -T "$tmp/list" | tar -xf - -C "$tmp/theta"
done
# The small data files the sources include (the big tables, the abstractions and HRC's data stay out), and the root files
# the crates read at compile time.
git ls-files crates/theta-preflop/data | grep -v '/abstractions/' | while read -r f; do
  [ "$(wc -c < "$f")" -lt 1000000 ] && echo "$f"
done > "$tmp/list"
echo version.txt >> "$tmp/list"; echo programs.toml >> "$tmp/list"
tar -cf - -T "$tmp/list" | tar -xf - -C "$tmp/theta"
# bunch2.tbn (7 MB, incompressible) is compiled into theta-preflop's bunching tables, which the Monte Carlo engine never reads: an
# empty stand-in keeps the include working.
: > "$tmp/theta/crates/theta-preflop/data/bunch2.tbn"
# The manifests name examples the slice does not carry (and does not build): empty stand-ins, so cargo reads them.
for c in theta-postflop theta-preflop; do
  for n in $(sed -n '/^\[\[example\]\]/{n;s/^name = "\(.*\)"/\1/p}' "crates/$c/Cargo.toml"); do
    f="$tmp/theta/crates/$c/examples/$n.rs"
    [ -e "$f" ] || { mkdir -p "$(dirname "$f")"; echo "fn main() {}" > "$f"; }
  done
done
git ls-files scripts/gpu-cloud | tar -cf - -T - | tar -xf - -C "$tmp/theta"
cp Cargo.lock "$tmp/theta/"
python3 - "$tmp/theta" <<'PY'
import re, sys
s = open("Cargo.toml").read()
s = re.sub(r"members = \[.*?\]\n", 'members = ["crates/theta-runtime", "crates/theta-cards", "crates/theta-payout", "crates/theta-preflop", "crates/theta-postflop"]\n', s, flags=re.S, count=1)
s = re.sub(r"exclude = \[.*?\]\n", "", s)
open(sys.argv[1] + "/Cargo.toml", "w").write(s)
PY
tar -C "$tmp/theta" -czf "$OUT" .
echo "bundle: $OUT ($(wc -c < "$OUT") bytes gzip, $(tar -tzf "$OUT" | wc -l) files)"
