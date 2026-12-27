#!/bin/bash
# Random flops (narrow, polar, 3-bet and 4-bet pots, one to three sizes) and the 3-way flop under the averaging weights t^2, t^3
# and t^4: iterations, not times (examples/averaging_bench.rs; results/averaging_weight_fast_2026-12-24). Run inside a Runpod CPU pod:
#   runpod.sh launch --cpu cpu3g --vcpu 16 --code --script scripts/gpu-cloud/averaging_flops.sh --minutes 40 --yes
# Results: printed as a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh does (runpod.sh fetch POD).
# Every spot is postflop, chip EV, no ante; the dead money is in the pot.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-40}; IDLE=${THETA_IDLE_MINUTES:-10}
OUT="$THETA/results/gpu_cloud_averaging_flops"; mkdir -p "$OUT/raw"
END=$(( $(date +%s) + (MINUTES - 5) * 60 ))
say() { echo "[averaging $(date -u +%H:%M:%S)] $*"; }
pack() {
  local tgz="$STATE/$(basename "$OUT").tgz"
  tar -C "$(dirname "$OUT")" -czf "$tgz" "$(basename "$OUT")"; echo "$tgz" > "$STATE/done"
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
  base64 -w 0 "$tgz" | fold -w 1000; echo; echo "=====THETA-RESULTS-END====="
}
if [ -f "$STATE/done" ]; then pack; sleep $((IDLE * 60)); exit 0; fi
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git zlib1g-dev libzstd-dev libxml2-dev > /dev/null
command -v cargo > /dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
. "$HOME/.cargo/env"
cd "$THETA" || exit 1
{ date -u +%Y-%m-%dT%H:%M:%SZ; git rev-parse HEAD; nproc; grep -m1 'model name' /proc/cpuinfo; free -g | sed -n 2p; cat /sys/fs/cgroup/cpu.max; rustc --version; } > "$OUT/machine.txt" 2>&1
say "build"
if ! CARGO_TARGET_DIR=/root/new cargo build --release --locked -p theta-postflop --example averaging_bench > "$OUT/raw/build.txt" 2>&1; then
  tail -20 "$OUT/raw/build.txt"; pack; sleep 120; exit 1
fi
A=/root/new/release/examples/averaging_bench
# One flop per thread: every thread takes its own seeds until the time is up (what finished is kept).
left=$((END - $(date +%s)))
for i in $(seq 1 12); do
  RAYON_NUM_THREADS=1 timeout "$left" "$A" flops $((i * 1000)) $((i * 1000 + 999)) > "$OUT/raw/flops_$i.tsv" 2> "$OUT/raw/flops_$i.log" &
done
RAYON_NUM_THREADS=4 timeout "$left" "$A" three flop > "$OUT/raw/three_flop.tsv" 2> "$OUT/raw/three_flop.log" &
wait
say "$(cat "$OUT"/raw/flops_*.tsv | wc -l) lines"
pack
say "done"
sleep $((IDLE * 60))
