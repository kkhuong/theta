#!/bin/bash
# Second list (2026-12-23): every kind of board; the first list ran as commit 73e683409's version.
# Averaging weights t^2, t^3 and t^4 (examples/kernel_bench.rs; results/averaging_weight_2026-12-23). Run inside a Runpod
# CPU pod by runpod.sh:
#   runpod.sh launch --cpu cpu3g --vcpu 32 --code --script scripts/gpu-cloud/averaging_weight.sh --minutes 90 --yes
# Results: printed as a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh does (runpod.sh fetch POD).
# Every spot is postflop, no ante; the dead money is in the pot.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-90}; IDLE=${THETA_IDLE_MINUTES:-10}
OUT="$THETA/results/gpu_cloud_averaging_boards"; mkdir -p "$OUT/raw"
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
command -v cargo > /dev/null || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
. "$HOME/.cargo/env"
cd "$THETA" || exit 1
{ date -u +%Y-%m-%dT%H:%M:%SZ; git rev-parse HEAD; nproc; grep -m1 'model name' /proc/cpuinfo; free -g | sed -n 2p; rustc --version; } > "$OUT/machine.txt"
say "build"
if ! cargo build --release --locked -p theta-postflop --example kernel_bench > "$OUT/raw/build.txt" 2>&1; then
  tail -20 "$OUT/raw/build.txt"; pack; sleep 120; exit 1
fi
B=$CARGO_TARGET_DIR/release/examples/kernel_bench
# Iterations to 0.3 % and 0.1 % of the pot. Boards: rainbow dry and connected, two-tone, monotone, paired, trips, from ace
# high to low.
RAINBOW="Kh7d2c Ah8d3c AhKdQc Qh8d3c QhJdTc Jh8d5c Th6d2c 9h6d2c 9h8d7c 7h5d3c 5h4d2c"
TWOTONE="Ks7s2h As9s4h QsJs7d Ts9s5d 9s5s2d 8s7s3d 6s5s4d"
MONO="Ks7s2s As8s3s QsJs9s 9s7s4s 6s5s4s"
PAIRED="KhKd7c AhAd6c JsJd6s 9h9d4c 8d8c3h 4h4d2c Kh4d4c 7h7d7c"
run() { # name for the files, spot, 16-bit storage
  local left=$((END - $(date +%s))) f="$1_c$3"; [ "$left" -gt 60 ] || { echo "$f skipped: time" >> "$OUT/skipped.txt"; return; }
  THETA_KB_COMPRESS=$3 THETA_KB_TARGETS=0.3,0.1 timeout "$left" "$B" "$2" dcfr,dcfr-g3,dcfr-g4 1 > "$OUT/raw/$f.tsv" 2> "$OUT/raw/$f.log"; local rc=$?
  [ $rc = 0 ] || echo "$f exit $rc" >> "$OUT/skipped.txt"
  say "$f: exit $rc"; tail -3 "$OUT/raw/$f.tsv"
}
ALL="$RAINBOW $TWOTONE $MONO $PAIRED"
for b in $ALL; do run "flop_$b" "flop:$b" 0; done
# Turns and rivers: each flop with a blank or a card that changes the board.
for b in Kh7d2c5s Kh7d2cKs AhKdQcJs 9h6d2cTh 9h8d7c6s Ks7s2h4s As9s4h9d Ks7s2s3d 9s7s4s2s KhKd7c7s 4h4d2cAs QsJs7d8c; do run "turn_$b" "turn:$b" 0; run "turn_$b" "turn:$b" 1; done
for b in Kh7d2c5s9h AhKdQcJsTh 9h6d2cThJh Ks7s2h4sQd As9s4h9d9c Ks7s2s3d8s KhKd7c7s2d 4h4d2cAs5d; do run "river_$b" "river:$b" 0; run "river_$b" "river:$b" 1; done
for b in $ALL; do run "short_$b" "short:$b" 0; done
for b in Kh7d2c 9h6d2c Ks7s2h 9s7s4s KhKd7c 9h8d7c; do run "flop_$b" "flop:$b" 1; done
pack
say "done"
sleep $((IDLE * 60))
