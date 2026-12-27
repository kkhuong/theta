#!/bin/bash
# The fresh flop check of the averaging weights (examples/averaging_check.rs; results/averaging_flop_check_2026-12-24, whose rule
# was pushed first): iterations, not times. Run inside a Runpod CPU pod:
#   runpod.sh launch --cpu cpu3g --vcpu 16 --code --script scripts/gpu-cloud/averaging_check.sh --minutes 110 --yes
# Results: printed as a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh does (runpod.sh fetch POD).
# Every spot is postflop, chip EV, no ante; the dead money is in the pot.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-110}; IDLE=${THETA_IDLE_MINUTES:-10}
OUT="$THETA/results/gpu_cloud_averaging_check"; mkdir -p "$OUT/raw"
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
if ! CARGO_TARGET_DIR=/root/new cargo build --release --locked -p theta-postflop --example averaging_check > "$OUT/raw/build.txt" 2>&1; then
  tail -20 "$OUT/raw/build.txt"; pack; sleep 120; exit 1
fi
A=/root/new/release/examples/averaging_check
# Heaviest first, so that what the time leaves out is small: the spots over 3 GB two at a time (the averages take about twice the solve's
# memory again), then the rest four at a time, then the light ones, which another machine runs too (the counts do not depend on it).
export A OUT END
one() {
  local left=$((END - $(date +%s))); [ "$left" -gt 30 ] || { echo "$1 not started: time" >> "$OUT/skipped.txt"; return; }
  timeout "$left" "$A" run "$1" > "$OUT/raw/spot_$1.tsv" 2> "$OUT/raw/spot_$1.log" || echo "$1 exit $?" >> "$OUT/skipped.txt"
}
export -f one
BIG="112 105 81 32 25 145 10 128 0 8 113 41 57"
MID="73 98 17 104 36 42 34 58 64 24 40 1 9 61 30 137 55 117 148 86 80 121 90 97 74 11 106 130 144 3 76 88 92 115 114 39 49 102 139 19 124 16 84 4 151"
LIGHT="20 116 60 122 44 135 89 94 143 33 29 123 134 136 111 21 109 72 51 75 67 129 110 77 18 48 119 107 31 5 150 120 13 87 27 96 83 56 37 147 138 131 65 52 149 141 179 153 127 23 38 62 85 146 71 43 50 184 125 152 53 132 45 82 68 47 6 103 91 26 154 35 160 99 7 168 177 70 66 140 126 118 28 12 142 108 79 178 54 101 185 169 133 155 59 22 46 95 2 162 69 186 63 15 14 164 93 156 187 100 176 161 166 180 183 188 163 191 174 158 190 78 182 175 159 167 181 157 170 165 171 172 173 189"
RAYON_NUM_THREADS=8 xargs -P 2 -n 1 bash -c 'one "$0"' <<< "$BIG"; say "big done"
RAYON_NUM_THREADS=4 xargs -P 4 -n 1 bash -c 'one "$0"' <<< "$MID"; say "mid done"
RAYON_NUM_THREADS=1 xargs -P 16 -n 1 bash -c 'one "$0"' <<< "$LIGHT"; say "light done"
find "$OUT/raw" -name 'spot_*.log' -empty -delete
pack
say "done"
sleep $((IDLE * 60))
