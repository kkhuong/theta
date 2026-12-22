#!/bin/bash
# Builds theta tuned for the processor of the machine it runs on (Apple silicon, an x86_64 or ARM
# Linux server, FreeBSD), next to the ordinary build, and only uses it if it gives the same results.
#
#   scripts/build-native.sh            build both, check, print the directory of the binaries to use
#   scripts/build-native.sh --fast     thin LTO (quicker to build; the shipped build is fat LTO)
#   scripts/build-native.sh --check PORTABLE_DIR NATIVE_DIR    no builds: compare two existing builds
#   THETA_FEATURES=theta-cli/gpu,theta-server/gpu scripts/build-native.sh   with cargo features (scripts/setup.sh --native)
#
# The ordinary build (target/release/{theta,theta-upi,theta-website}) runs on any machine of its kind
# and is what gets shipped. The tuned one (target-native/release/...) may use instructions only this
# processor has (x86_64: AVX2, FMA, AVX-512 where present; arm64: the core's own extensions and
# scheduling), so it is built on the machine that will run it and never copied to another.
#
# Rust does not contract a*b+c into an FMA or reorder float sums on its own, and theta's `mul_add`
# calls are always fused (in hardware, or in software when the target has no FMA), so both builds
# should compute the same bits. This script checks that on solves that go through every model and
# storage (scripts/same-bits.sh) and falls back to the ordinary build if anything differs. For an x86_64
# build to ship, scripts/build-x86-v3.sh builds a portable x86-64-v3 one instead (any Haswell or later).
#
# Prints, as its last line, the directory that holds the binaries to use.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export THETA_DATA_DIR="${THETA_DATA_DIR:-$ROOT/crates/theta-preflop/data}"
if [ "${1:-}" = "--fast" ]; then export CARGO_PROFILE_RELEASE_LTO=thin; fi
PACKAGES=(-p theta-cli -p theta-pio -p theta-server)
# THETA_FEATURES: cargo features for both builds (scripts/setup.sh passes the GPU one, e.g. theta-cli/gpu-cubecl,theta-server/gpu-cubecl).
[ -n "${THETA_FEATURES:-}" ] && PACKAGES+=(--features "$THETA_FEATURES")
PORTABLE_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/release"
NATIVE_DIR="$ROOT/target-native/release"

CHECK_ONLY=0
if [ "${1:-}" = "--check" ]; then CHECK_ONLY=1; PORTABLE_DIR="$2"; NATIVE_DIR="$3"; fi

if [ "$CHECK_ONLY" = 0 ]; then
echo "Building theta (portable) ..." >&2
cargo build --release "${PACKAGES[@]}" >&2
echo "Building theta (tuned for this processor: $(rustc --print=cfg -C target-cpu=native | grep -oE '^target_feature="(avx512f|avx2|fma|neon|sve|sve2|dotprod|i8mm)"$' | cut -d'"' -f2 | tr '\n' ' ')) ..." >&2
# x86_64: no gather / scatter instructions (LLVM tuning features; the instruction set is the same). With AVX-512,
# LLVM vectorises the showdown and fold sweeps' card-indexed loops with gathers and scatters: the native build was
# twice as slow as x86-64-v3 on an Intel Xeon (Ice Lake) and 4-22 % slower on AMD Zen 4; without them it is as fast
# as x86-64-v3 or a little faster (results/cpu_x86_2026-12-20). rustc notes once per crate that these two are not
# Rust features: `-A warnings` hides that note (the portable build above shows the code's own warnings).
NATIVE_FLAGS="-C target-cpu=native"
case "$(uname -m)" in x86_64|amd64) NATIVE_FLAGS+=" -C target-feature=+prefer-no-gather,+prefer-no-scatter -A warnings" ;; esac
if ! RUSTFLAGS="${RUSTFLAGS:-} $NATIVE_FLAGS" CARGO_TARGET_DIR="$ROOT/target-native" \
    cargo build --release "${PACKAGES[@]}" >&2; then
  echo "The tuned build failed; using the portable one." >&2
  echo "$PORTABLE_DIR"
  exit 0
fi
fi

# The same solves through both builds, answers compared byte for byte: scripts/same-bits.sh (every model and
# storage, theta-upi under every algorithm).
if "$ROOT/scripts/same-bits.sh" "$PORTABLE_DIR" "$NATIVE_DIR" >&2; then
  echo "The tuned build gives the same results; using it." >&2
  echo "$NATIVE_DIR"
else
  echo "The tuned build does not give the same results here; using the portable one." >&2
  echo "$PORTABLE_DIR"
fi
