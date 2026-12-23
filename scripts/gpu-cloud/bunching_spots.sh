#!/bin/bash
# The cheap bunching model against `separable` and `exact` on more spots (examples/bunching_value.rs `methods`;
# results/bunching_more_spots_2026-12-23). Run inside a Runpod CPU pod by runpod.sh:
#   runpod.sh launch --cpu cpu5c --vcpu 32 --code --script scripts/gpu-cloud/bunching_spots.sh --minutes 90 --yes
# Results: printed as a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh does (runpod.sh fetch POD).
# Every spot is postflop, no ante; the dead money is in the pot.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-90}; IDLE=${THETA_IDLE_MINUTES:-10}
OUT="$THETA/results/gpu_cloud_bunching_spots2"; mkdir -p "$OUT/raw"
END=$(( $(date +%s) + (MINUTES - 5) * 60 ))
say() { echo "[bunching $(date -u +%H:%M:%S)] $*"; }
pack() {
  local tgz="$STATE/$(basename "$OUT").tgz"
  tar -C "$(dirname "$OUT")" -czf "$tgz" "$(basename "$OUT")"; echo "$tgz" > "$STATE/done"
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
  base64 -w 0 "$tgz" | fold -w 1000; echo; echo "=====THETA-RESULTS-END====="
}
if [ -f "$STATE/done" ]; then pack; sleep $((IDLE * 60)); exit 0; fi
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never CARGO_TARGET_DIR=/root/theta-target
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git zlib1g-dev libzstd-dev libxml2-dev > /dev/null
command -v cargo > /dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable > /dev/null 2>&1
. "$HOME/.cargo/env"
cd "$THETA" || exit 1
{ date -u +%Y-%m-%dT%H:%M:%SZ; git rev-parse HEAD; nproc; grep -m1 'model name' /proc/cpuinfo; free -g | sed -n 2p; rustc --version; } > "$OUT/machine.txt"
say "build"
if ! cargo build --release --locked -p theta-postflop --example bunching_value > "$OUT/raw/build.txt" 2>&1; then
  tail -20 "$OUT/raw/build.txt"; pack; sleep 120; exit 1
fi
B=$CARGO_TARGET_DIR/release/examples/bunching_value
run() { # spot, flags: one at a time (the timings need the whole machine)
  local left=$((END - $(date +%s))); [ "$left" -gt 60 ] || { say "no time left for $1"; echo "$1 skipped: time" >> "$OUT/skipped.txt"; return; }
  timeout "$left" "$B" methods "$@" > "$OUT/raw/$1.txt" 2>&1; local rc=$?
  [ $rc = 0 ] || echo "$1 exit $rc" >> "$OUT/skipped.txt"
  say "$1: exit $rc"; tail -4 "$OUT/raw/$1.txt"
}
D="$OUT/spots"
# The spots the first pod (same script at 9434346f0, the list's order, 120 min) had no time for: its last ones, `exact` as
# the reference on the narrow 3-bet pots, then the first study's four. What does not fit the time is in skipped.txt.
run 3bp_8d8c3h "$OUT/exact" --exact 1
run 3bp_QsJs7d "$OUT/exact" --exact 1
for s in srp20_9s8s4d sb_bb_As7h4d sb_bb_Td6s3h 3bp_Kh7d2c srp_8d8c3h srp_Kh7d2c srp_6s5s4d; do run "$s" "$D"; done
pack
say "done"
sleep $((IDLE * 60))
