#!/bin/bash
# Averaging weights t^2, t^3 and t^4 (examples/kernel_bench.rs; results/averaging_weight_2026-12-23). Run inside a Runpod
# CPU pod by runpod.sh:
#   runpod.sh launch --cpu cpu3g --vcpu 32 --code --script scripts/gpu-cloud/averaging_weight.sh --minutes 90 --yes
# Results: printed as a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh does (runpod.sh fetch POD).
# Every spot is postflop, no ante; the dead money is in the pot.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-90}; IDLE=${THETA_IDLE_MINUTES:-10}
OUT="$THETA/results/gpu_cloud_averaging_weight"; mkdir -p "$OUT/raw"
END=$(( $(date +%s) + (MINUTES - 5) * 60 ))
say() { echo "[averaging $(date -u +%H:%M:%S)] $*"; }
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
if ! cargo build --release --locked -p theta-postflop --example kernel_bench > "$OUT/raw/build.txt" 2>&1; then
  tail -20 "$OUT/raw/build.txt"; pack; sleep 120; exit 1
fi
B=$CARGO_TARGET_DIR/release/examples/kernel_bench
# Iterations to 0.3 % and 0.1 % of the pot, f32 then 16-bit; the full-menu flop is flop_srp20 (33 and 75 % bets).
for c in 0 1; do
  for s in river_srp turn_srp flop_small flop_twotone flop_mono flop_srp20; do
    left=$((END - $(date +%s))); [ "$left" -gt 60 ] || { echo "$s 16-bit=$c skipped: time" >> "$OUT/skipped.txt"; continue; }
    THETA_KB_COMPRESS=$c THETA_KB_TARGETS=0.3,0.1 timeout "$left" "$B" "$s" dcfr,dcfr-g3,dcfr-g4 1 > "$OUT/raw/${s}_c$c.tsv" 2> "$OUT/raw/${s}_c$c.log"; rc=$?
    [ $rc = 0 ] || echo "$s 16-bit=$c exit $rc" >> "$OUT/skipped.txt"
    say "$s 16-bit=$c: exit $rc"; tail -3 "$OUT/raw/${s}_c$c.tsv"
  done
done
pack
say "done"
sleep $((IDLE * 60))
