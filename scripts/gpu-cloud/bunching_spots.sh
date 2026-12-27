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
OUT="$THETA/results/gpu_cloud_bunching_boards"; mkdir -p "$OUT/raw"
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
command -v cargo > /dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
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
  rm -f "$D"/.*.theta # a run cut short leaves its strategy snapshots (large), which pack would print
  [ $rc = 0 ] || echo "$1 exit $rc" >> "$OUT/skipped.txt"
  say "$1: exit $rc"; tail -4 "$OUT/raw/$1.txt"
}
D="$OUT/spots"
# Third list: board types the first two (9434346f0; e.g. K72, A83, QJ7, T98, K84 monotone, 542, 654, 883) leave out: broadway,
# nine-high dry and two-tone, connected, low rainbow, ace- and king-high two-tone, monotone, paired high, middle and low,
# trips. 0.3 % of the pot: the losses compared are mostly 0.6 % and up (smallest seen: 0.37 %). What does not fit the time is in skipped.txt.
for b in 9h6d2c 9s7s4s KhKd7c Ks7s2h AhKdQc 9h8d7c 4h4d2c As8s3s 9s5s2d AhAd6c 7h5d3c Kh4d4c As9s4h JsJd6s 7h7d7c 6s5s4s; do run "srp_$b" "$D" --accuracy 0.3; done
for b in 9h6d2c 9s7s4s KhKd7c; do run "3bp_$b" "$D" --accuracy 0.3; done
pack
say "done"
sleep $((IDLE * 60))
