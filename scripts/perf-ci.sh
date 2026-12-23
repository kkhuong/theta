#!/bin/bash
# The CI speed-regression check's measurement (.github/workflows/perf.yml; docs/PLATFORMS.md "Speed regressions in
# CI"). On one runner, in one job: a few small fixed solves of scripts/bench.sh, in rounds, with the calibration
# workload scripts/perf_calib.rs (fixed CPU + memory work, independent of Theta's code) timed before the first round
# and after every round. scripts/perf_ci.py then divides each solve's median time by the calibration's median and
# compares that ratio with the baseline of the same runner type (results/perf_ci/baseline.json).
#
#   scripts/perf-ci.sh OUT_DIR [--rounds N] [--only a,b] [--bin BIN_DIR]
#
# BIN_DIR (default target/release) holds the release builds bench.sh needs:
#   cargo build --release --locked -p theta-postflop -p theta-play -p theta-preflop -p theta-cli \
#       --example pf_perf --example pf_mem --example pf_perf_play --example fgs_bench --bin theta
# Writes OUT_DIR/calib.tsv (round, single_s, multi_s), OUT_DIR/bench/ (bench.sh's runs.tsv, meta.txt: one row per case
# and round), OUT_DIR/machine.txt and OUT_DIR/bench.log. One untimed warm-up round comes first (page cache, CPU
# clocks). Timings run at any hour here (BENCH_ANYTIME): this is for CI runners, not the owner's Mac's night window.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT=${1:?OUT_DIR}; shift
ROUNDS=7
# Small solves, 0.3-10 s each on a 4-vCPU runner: postflop DCFR (turn: every core; river2k: one thread), a .theta
# save + load, a tree build, Play's turn re-solve, FGS (two depths), the MTT DE-ICM tree, enumerated 6-max Nash and
# one-thread Monte Carlo. Never k72r or report (minutes on a runner).
ONLY="turn,river2k,save,treebuild,play_turn,fgs_ft9_1,fgs_ft6_2,mtt1000,nash6,mc6_det"
BIN="$ROOT/target/release"
while [ $# -gt 0 ]; do
  case $1 in
    --rounds) ROUNDS=$2; shift ;;
    --only) ONLY=$2; shift ;;
    --bin) BIN=$2; shift ;;
    *) echo "perf-ci.sh: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
export BENCH_ANYTIME=1 BENCH_NO_WAIT=1 BENCH_LOCK="$OUT/.lock"
EXE=; case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) EXE=.exe ;; esac

# The processor's name: the baseline is kept per runner type and processor model (runners of one label vary).
cpu_name() {
  local n
  n=$(sysctl -n machdep.cpu.brand_string 2>/dev/null)
  [ -n "$n" ] || n=$(sed -n 's/^model name[^:]*: *//p' /proc/cpuinfo 2>/dev/null | head -1)
  [ -n "$n" ] || n=$(lscpu 2>/dev/null | sed -n 's/^Model name: *//p' | head -1)
  [ -n "$n" ] || n=$(powershell -NoProfile -Command '(Get-CimInstance Win32_Processor).Name' 2>/dev/null | head -1)
  echo "$n" | tr -s ' ' | sed 's/ *$//; s/\r//'
}
{
  echo "os: $(uname -sr)"
  echo "arch: $(uname -m)"
  echo "cpu: $(cpu_name)"
  echo "cpus: $(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo "${NUMBER_OF_PROCESSORS:-?}")"
  echo "rustc: $(rustc -V)"
  echo "commit: $(git -C "$ROOT" rev-parse --short HEAD 2>/dev/null)"
  echo "rounds: $ROUNDS"
  echo "cases: $ONLY"
} > "$OUT/machine.txt"
cat "$OUT/machine.txt"

rustc --edition 2021 -C opt-level=3 -C codegen-units=1 "$ROOT/scripts/perf_calib.rs" -o "$OUT/perf_calib$EXE" || exit 1
printf 'round\tsingle_s\tmulti_s\n' > "$OUT/calib.tsv"
calib() { printf '%s\t%s\n' "$1" "$("$OUT/perf_calib$EXE")" | tee -a "$OUT/calib.tsv"; }

echo "== warm-up round (not counted)"
"$ROOT/scripts/bench.sh" run "$BIN" "$OUT/warmup" --reps 1 --only "$ONLY" >> "$OUT/bench.log" 2>&1
calib 0
rc=0
for r in $(seq 1 "$ROUNDS"); do
  echo "== round $r of $ROUNDS"
  "$ROOT/scripts/bench.sh" run "$BIN" "$OUT/bench" --reps 1 --only "$ONLY" 2>&1 | tee -a "$OUT/bench.log" | grep ' rep ' || rc=1
  calib "$r"
done
rm -rf "$OUT/warmup" "$OUT/bench/raw" "$OUT/perf_calib$EXE" "$OUT/perf_calib.pdb" "$OUT/.lock"
exit $rc
