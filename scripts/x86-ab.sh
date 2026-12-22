#!/bin/bash
# Phase 2 of the cross-platform plan (docs/ROADMAP.md): on a real x86_64 machine, is the x86-64-v3 build (AVX2, FMA,
# BMI2) faster than the portable baseline, with the same answers? the owner's rule: keep only what measures faster.
#
#   scripts/x86-ab.sh OUT_DIR [--reps 5] [--only a,b] [--skip a,b] [--skip-long] [--fast]
#
# 1. checks this is an x86_64 machine whose processor has every x86-64-v3 feature (Linux /proc/cpuinfo, macOS
#    sysctl, else the built program's own check);
# 2. builds both, shipped profile (fat LTO; --fast: thin) with the benchmark examples: scripts/build-x86-v3.sh --bench;
# 3. scripts/same-bits.sh: every answer must be the same bits, else it stops (a difference is a bug);
# 4. scripts/bench.sh ab BASE V3 OUT_DIR (the two builds alternate case by case under one lock), then
#    `bench.sh compare` in exact mode: any changed fingerprint is flagged;
# 5. writes OUT_DIR/README.md with the machine, the commands and the medians (bench.sh's summary.md of each side).
#
# Run on a quiet machine (bench.sh waits for one: no cargo / rustc, load under 3), outside the Mac's night window
# rules (they apply to the owner's Mac only: set BENCH_ANYTIME=1 elsewhere). Linux and macOS (Intel) are supported;
# Windows through Git Bash, not yet tried there (bench.sh then times with bash's `time`: wall and CPU, no memory). Needs cargo, git,
# perl and python3 (or snake). After the run: copy OUT_DIR into theta/results/ and record the verdict in
# docs/PLATFORMS.md ("x86_64: AVX2 and FMA"; on 2026-12-20 v3 was faster on five machines and became the default).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -ge 1 ] || { sed -n '2,/^set /p' "$0" | grep '^#'; exit 2; }
OUT=$1; shift
BUILD_ARGS=(--bench) RUN_ARGS=()
while [ $# -gt 0 ]; do
  case $1 in
    --fast) BUILD_ARGS+=(--fast) ;;
    --reps|--only|--skip) RUN_ARGS+=("$1" "$2"); shift ;;
    --skip-long) RUN_ARGS+=("$1") ;;
    *) echo "x86-ab.sh: unknown option $1" >&2; exit 2 ;;
  esac
  shift
done
case "$(uname -m)" in x86_64|amd64) ;; *) echo "x86-ab.sh: run this on an x86_64 machine (this is $(uname -m))" >&2; exit 2 ;; esac
# The processor: x86-64-v3 = AVX, AVX2, BMI1, BMI2, F16C, FMA, LZCNT (abm), MOVBE, XSAVE (+ v2).
flags=""
if [ -r /proc/cpuinfo ]; then flags=$(grep -m1 '^flags' /proc/cpuinfo)
elif command -v sysctl > /dev/null; then flags=$(sysctl -n machdep.cpu.features machdep.cpu.leaf7_features 2>/dev/null | tr 'A-Z' 'a-z' | tr '\n' ' ' | sed 's/avx1\.0/avx/'); fi
if [ -n "$flags" ]; then
  for f in avx avx2 bmi1 bmi2 f16c fma movbe xsave; do
    echo " $flags " | grep -qw "$f" || { echo "x86-ab.sh: this processor lacks $f: no x86-64-v3 to compare" >&2; exit 2; }
  done
fi
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
echo "== building both (scripts/build-x86-v3.sh ${BUILD_ARGS[*]})"
dirs=$("$ROOT/scripts/build-x86-v3.sh" "${BUILD_ARGS[@]}" 2> "$OUT/build.log") || { tail -30 "$OUT/build.log"; exit 1; }
BASE=$(echo "$dirs" | sed -n 's/^BASE=//p'); V3=$(echo "$dirs" | sed -n 's/^V3=//p')
echo "$dirs" > "$OUT/dirs.txt"
grep -E '^  |^same-bits' "$OUT/build.log" > "$OUT/same_bits.txt" || true
cat "$OUT/same_bits.txt"
echo "== timing: scripts/bench.sh ab (base = baseline, new = x86-64-v3)"
export BENCH_ANYTIME=${BENCH_ANYTIME:-1}
# Only a changed answer (or a missing case / unstable repeat) fails the run; speed and memory changes warn (WARN-TIME,
# WARN-MEMORY in the tables), are recorded, and leave the exit status alone.
rc=0
BENCH_WARN_PERF=1 "$ROOT/scripts/bench.sh" ab "$BASE" "$V3" "$OUT" ${RUN_ARGS[@]+"${RUN_ARGS[@]}"} | tee "$OUT/ab.txt" || rc=1
echo "== exact answers: scripts/bench.sh compare (any changed fingerprint is flagged)"
"$ROOT/scripts/bench.sh" compare --warn-perf "$OUT/base" "$OUT/new" | tee "$OUT/compare_exact.txt" || rc=1
cpu=$(sed -n 's/^model name[^:]*: //p' /proc/cpuinfo 2>/dev/null | head -1)
[ -n "$cpu" ] || cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo unknown)
{
  echo "# x86-64-v3 against the baseline build ($(date +%F))"
  echo
  echo "Machine: $cpu, $(nproc 2>/dev/null || sysctl -n hw.ncpu) logical CPUs, $(uname -sr). theta $(git -C "$ROOT" rev-parse --short HEAD)."
  echo "Command: \`scripts/x86-ab.sh $OUT ${BUILD_ARGS[*]} ${RUN_ARGS[*]:-}\`. Builds: \`$BASE\` (baseline) and \`$V3\` (x86-64-v3)."
  echo "Ante: as scripts/bench.sh's cases (postflop no ante; preflop a BB ante of 1bb first, from the stack)."
  echo
  echo "## Same bits (scripts/same-bits.sh)"; echo; echo '```'; cat "$OUT/same_bits.txt"; echo '```'
  echo; echo "## Medians: baseline (base)"; echo; cat "$OUT/base/summary.md" 2>/dev/null
  echo; echo "## Medians: x86-64-v3 (new)"; echo; cat "$OUT/new/summary.md" 2>/dev/null
  echo; echo "## Exact comparison (bench.sh compare)"; echo; echo '```'; cat "$OUT/compare_exact.txt"; echo '```'
  echo; echo "## Verdict"; echo; echo "(to write: per case faster / slower, and whether THETA_X86_LEVEL=auto becomes the default)"
} > "$OUT/README.md"
echo "== written $OUT/README.md"
exit $rc
