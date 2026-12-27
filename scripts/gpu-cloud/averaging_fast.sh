#!/bin/bash
# Timings of the averaging weights t^2, t^3 and t^4 in the fast loop, and the default's speed before and after the change
# (examples/averaging_bench.rs, kernel_bench.rs; results/averaging_weight_fast_2026-12-24). Run inside a Runpod CPU pod:
#   runpod.sh launch --cpu cpu3g --vcpu 16 --code --script scripts/gpu-cloud/averaging_fast.sh --minutes 80 --yes
# Results: printed as a base64 tarball between the THETA-RESULTS markers, as bench_gpu.sh does (runpod.sh fetch POD).
# Every spot is postflop, chip EV, no ante; the dead money is in the pot.
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench; mkdir -p "$STATE"
MINUTES=${THETA_BENCH_MINUTES:-80}; IDLE=${THETA_IDLE_MINUTES:-10}
OUT="$THETA/results/gpu_cloud_averaging_fast"; mkdir -p "$OUT/raw"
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
# The code before the change: the public commit the patch was put on.
git worktree add -f /root/base HEAD > "$OUT/raw/base.txt" 2>&1
build() { # checkout, target folder, examples
  local dir=$1 target=$2; shift 2
  (cd "$dir" && CARGO_TARGET_DIR=$target cargo build --release --locked -p theta-postflop "$@") > "$OUT/raw/build_$(basename "$target").txt" 2>&1 && return 0
  tail -20 "$OUT/raw/build_$(basename "$target").txt"; pack; sleep 120; exit 1
}
say "build"
build "$THETA" /root/new --example averaging_bench --example kernel_bench
build /root/base /root/old --example kernel_bench
A=/root/new/release/examples/averaging_bench
run() { # name, then averaging_bench's arguments
  local left=$((END - $(date +%s))) f=$1; shift
  [ "$left" -gt 60 ] || { echo "$f skipped: time" >> "$OUT/skipped.txt"; return; }
  timeout "$left" "$A" "$@" > "$OUT/raw/$f.tsv" 2> "$OUT/raw/$f.log" || echo "$f exit $? (what finished is kept)" >> "$OUT/skipped.txt"
  say "$f: $(wc -l < "$OUT/raw/$f.tsv") lines"; uptime >> "$OUT/load.txt"
}
# The default against itself before the change, the two programs alternating (and swapping who goes first).
for rep in 1 2 3 4 5 6 7 8; do
  for spot in "river_srp 60" "turn_srp 5" "flop_small 1"; do
    set -- $spot; order="old new"; [ $((rep % 2)) = 0 ] && order="new old"
    for w in $order; do
      /root/$w/release/examples/kernel_bench "$1" dcfr "$2" 2>> "$OUT/raw/default.log" | tail -1 | sed "s/^/$w\t$rep\t/" >> "$OUT/raw/default.tsv"
    done
  done
done
say "default before / after done"
run rivers time river:Kh7d2c5s9h,river:QsJs7d8c2s,river:9h9d4c4s2d,menu:Kh7d2c5s9h 40 0.3
run turns time turn:Kh7d2c5s,turn:QsJs7d8c,turn:9s7s4s2s,turn:KhKd7c7s,menu:Kh7d2c5s 10 0.3
run turns_tight time turn:Kh7d2c5s,turn:QsJs7d8c 6 0.05
run short time short:Kh7d2c,short:QsJs7d,short:9s7s4s,short:KhKd7c 5 0.3
run flops_1 time flop:Kh7d2c,flop:QsJs7d 5 0.3
run flops_2 time flop:9s7s4s,flop:KhKd7c 5 0.3
run wide time wide:Ks7s2h 3 0.3
pack
say "done"
sleep $((IDLE * 60))
