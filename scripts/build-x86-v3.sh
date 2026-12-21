#!/bin/bash
# Builds theta's programs twice for x86_64, the portable baseline and an x86-64-v3 build (AVX2, FMA, BMI2: Intel
# Haswell 2013 and later, AMD Excavator 2015 and Zen), puts the v3 programs in an `x86-64-v3/` folder next to the
# baseline ones (where `THETA_X86_LEVEL=auto` finds them: crates/theta-runtime/src/x86_level.rs), and checks that
# both compute the same bits (scripts/same-bits.sh). Cross-platform phase 1, 2026-12-18; docs/PLATFORMS.md,
# "x86_64: AVX2 and FMA". The baseline programs start the v3 ones on an x86-64-v3 processor by default (since
# 2026-12-20, measured 5-15 % faster: results/cpu_x86_2026-12-20); THETA_X86_LEVEL=baseline keeps the baseline.
#
#   scripts/build-x86-v3.sh                          on an x86_64 machine (Linux, macOS, Windows' Git Bash)
#   scripts/build-x86-v3.sh --target x86_64-apple-darwin
#                                                    from Apple silicon; the check then runs under Rosetta 2
#   options: --fast (thin LTO; the shipped build is fat LTO), --bench (also the examples scripts/bench.sh runs),
#            --profile P (default release; fast-test for a quick correctness build), --no-check
#
# Baseline: $CARGO_TARGET_DIR (default target/) /<target>/<profile>; v3: target-x86-64-v3/<target>/<profile>, copied
# into the baseline's x86-64-v3/. `--target` is always passed, so build scripts and proc macros stay baseline code
# for the machine that builds (RUSTFLAGS then apply to the target only).
# Rosetta 2 (macOS 26) runs AVX2 and FMA code but its CPUID reports neither, so the v3 programs refuse to start
# there unless THETA_X86_UNCHECKED=1; this script sets it for its check when it runs on Apple silicon.
# Prints BASE=dir and V3=dir as its last lines; exit 1 when the answers differ, 2 on a failed build.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
TARGET="" PROFILE=release BENCH=0 CHECK=1
while [ $# -gt 0 ]; do
  case $1 in
    --target) TARGET=$2; shift ;;
    --fast) export CARGO_PROFILE_RELEASE_LTO=thin ;;
    --bench) BENCH=1 ;;
    --profile) PROFILE=$2; shift ;;
    --no-check) CHECK=0 ;;
    *) sed -n '2,/^set /p' "$0" | grep '^#'; exit 2 ;;
  esac
  shift
done
HOST="$(rustc -vV | sed -n 's/^host: //p')"
TARGET=${TARGET:-$HOST}
case $TARGET in x86_64-*) ;; *) echo "build-x86-v3.sh: $TARGET is not an x86_64 target" >&2; exit 2 ;; esac
EXE=""; case $TARGET in *windows*) EXE=.exe ;; esac
BASE_TD="${CARGO_TARGET_DIR:-$ROOT/target}"
V3_TD="${THETA_V3_TARGET_DIR:-$ROOT/target-x86-64-v3}"
PROGRAMS=(theta theta-upi theta-website theta-data)
ARGS=(--profile "$PROFILE" --target "$TARGET" -p theta-cli -p theta-pio -p theta-server -p theta-data)
if [ $BENCH = 1 ]; then
  ARGS+=(-p theta-postflop -p theta-play -p theta-preflop --example pf_perf --example pf_mem --example pf_perf_play
         --example fgs_bench --bin theta --bin theta-upi --bin theta-website --bin theta-data)
fi
env_t="$(echo "$TARGET" | tr 'a-z-' 'A-Z_')"
echo "== baseline build ($TARGET, $PROFILE)" >&2
CARGO_TARGET_DIR="$BASE_TD" cargo build "${ARGS[@]}" >&2 || exit 2
echo "== x86-64-v3 build" >&2
env "CARGO_TARGET_${env_t}_RUSTFLAGS=-C target-cpu=x86-64-v3" CARGO_TARGET_DIR="$V3_TD" cargo build "${ARGS[@]}" >&2 || exit 2

BASE="$BASE_TD/$TARGET/$PROFILE" V3="$V3_TD/$TARGET/$PROFILE"
mkdir -p "$BASE/x86-64-v3"
for p in "${PROGRAMS[@]}"; do cp -p "$V3/$p$EXE" "$BASE/x86-64-v3/$p$EXE"; done
echo "v3 programs copied to $BASE/x86-64-v3 (the baseline programs start them on an x86-64-v3 processor; THETA_X86_LEVEL=baseline: not)" >&2

if [ $CHECK = 1 ]; then
  # Apple silicon runs the x86_64 programs under Rosetta 2, whose CPUID hides AVX2 (module docs of x86_level.rs).
  if [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ]; then export THETA_X86_UNCHECKED=1; fi
  status=0
  "$ROOT/scripts/same-bits.sh" "$BASE" "$V3" >&2 || status=$?
  echo "BASE=$BASE"
  echo "V3=$V3"
  [ $status = 0 ] || exit 1
else
  echo "BASE=$BASE"
  echo "V3=$V3"
fi
