#!/bin/bash
# Builds theta tuned for the processor of the machine it runs on (Apple silicon, an x86_64 or ARM
# Linux server, FreeBSD), next to the ordinary build, and only uses it if it gives the same results.
#
#   scripts/build-native.sh            build both, check, print the directory of the binaries to use
#   scripts/build-native.sh --fast     thin LTO (quicker to build; the shipped build is fat LTO)
#   scripts/build-native.sh --check PORTABLE_DIR NATIVE_DIR    no builds: compare two existing builds
#
# The ordinary build (target/release/{theta,theta-upi,theta-website}) runs on any machine of its kind
# and is what gets shipped. The tuned one (target-native/release/...) may use instructions only this
# processor has (x86_64: AVX2, FMA, AVX-512 where present; arm64: the core's own extensions and
# scheduling), so it is built on the machine that will run it and never copied to another.
#
# Rust does not contract a*b+c into an FMA or reorder float sums on its own, and theta's `mul_add`
# calls are always fused (in hardware, or in software when the target has no FMA), so both builds
# should compute the same bits. This script checks that on solves that go through every model (chip
# EV with postflop betting, ICM, MTT ICM both ways, FGS, an exact postflop solve) and falls back to
# the ordinary build if anything differs.
#
# Prints, as its last line, the directory that holds the binaries to use.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export THETA_DATA_DIR="${THETA_DATA_DIR:-$ROOT/crates/theta-preflop/data}"
if [ "${1:-}" = "--fast" ]; then export CARGO_PROFILE_RELEASE_LTO=thin; fi
PACKAGES=(-p theta-cli -p theta-pio -p theta-server)
PORTABLE_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/release"
NATIVE_DIR="$ROOT/target-native/release"

CHECK_ONLY=0
if [ "${1:-}" = "--check" ]; then CHECK_ONLY=1; PORTABLE_DIR="$2"; NATIVE_DIR="$3"; fi

if [ "$CHECK_ONLY" = 0 ]; then
echo "Building theta (portable) ..." >&2
cargo build --release "${PACKAGES[@]}" >&2
echo "Building theta (tuned for this processor: $(rustc --print=cfg -C target-cpu=native | grep -oE '^target_feature="(avx512f|avx2|fma|neon|sve|sve2|dotprod|i8mm)"$' | cut -d'"' -f2 | tr '\n' ' ')) ..." >&2
if ! RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=native" CARGO_TARGET_DIR="$ROOT/target-native" \
    cargo build --release "${PACKAGES[@]}" >&2; then
  echo "The tuned build failed; using the portable one." >&2
  echo "$PORTABLE_DIR"
  exit 0
fi
fi

CHECK="$(mktemp -d)"
trap 'rm -rf "$CHECK"' EXIT

# Small preflop solves through every model, one sampling thread so each run is repeatable.
TREE='{"type":"general","sizes_open_others":"2bb","sizes_open_bu":"2bb","sizes_open_sb":"3bb","sizes_open_bb":"3bb","allowed_flats_per_raise":[0,1,1,0,0],"allow_sb_complete":true}'
OTHERS="$(printf '28.4,%.0s' $(seq 1 120))"; OTHERS="[${OTHERS%,}]"
PAY="$(for i in $(seq 1 60); do printf '%s,' $((1000 / i)); done)"; PAY="[${PAY%,}]"
SIX='"stacks":[20,14,30,9,25,18],"big_blind":1,"small_blind":0.5,"ante":1,"ante_type":"bb_ante_first","tree":'"$TREE"
MC='"engine":"monte_carlo","postflop":{"type":"basic"},"threads":1,"seed":3,"iterations":20000'
echo "{$SIX,$MC}" > "$CHECK/cev.json"
echo "{$SIX,\"equity\":{\"model\":\"icm\",\"payouts\":[50,30,20]},$MC}" > "$CHECK/icm.json"
echo "{$SIX,\"equity\":{\"model\":\"mtt_icm\",\"payouts\":$PAY,\"other_stacks\":$OTHERS},$MC}" > "$CHECK/mtt_de.json"
echo "{$SIX,\"equity\":{\"model\":\"mtt_icm\",\"payouts\":$PAY,\"other_stacks\":$OTHERS,\"method\":\"hrc\"},\"iterations\":40}" > "$CHECK/mtt_hrc.json"
echo "{\"stacks\":[30,18,45,12,25],\"big_blind\":1,\"small_blind\":0.5,\"ante\":1,\"ante_type\":\"bb_ante_first\",\"tree\":$TREE,\"equity\":{\"model\":\"fgs\",\"payouts\":[50,30,20,10,5],\"depth\":1},\"iterations\":30}" > "$CHECK/fgs.json"

same=1
for case in cev icm mtt_de mtt_hrc fgs; do
  "$PORTABLE_DIR/theta" --json call nash "@$CHECK/$case.json" > "$CHECK/$case.portable" 2>&1 || same=0
  "$NATIVE_DIR/theta" --json call nash "@$CHECK/$case.json" > "$CHECK/$case.native" 2>&1 || same=0
  if cmp -s "$CHECK/$case.portable" "$CHECK/$case.native" && grep -q '"ev"' "$CHECK/$case.portable"; then
    echo "  check $case: same results" >&2
  else
    echo "  check $case: DIFFERENT results" >&2
    same=0
  fi
done

# An exact postflop solve (theta-upi, Pio's commands): strategies and EVs printed to full precision.
UPI="$ROOT/tools/upi-harness/scripts/river_polar.upi"
if [ -f "$UPI" ]; then
  "$PORTABLE_DIR/theta-upi" < "$UPI" 2>/dev/null > "$CHECK/upi.portable" || same=0
  "$NATIVE_DIR/theta-upi" < "$UPI" 2>/dev/null > "$CHECK/upi.native" || same=0
  # Lines with timings differ from run to run; everything else must match.
  if cmp -s <(grep -viE 'time|second|ms\b|speed' "$CHECK/upi.portable") <(grep -viE 'time|second|ms\b|speed' "$CHECK/upi.native") \
      && [ -s "$CHECK/upi.portable" ]; then
    echo "  check postflop: same results" >&2
  else
    echo "  check postflop: DIFFERENT results" >&2
    same=0
  fi
fi

if [ "$same" = 1 ]; then
  echo "The tuned build gives the same results; using it." >&2
  echo "$NATIVE_DIR"
else
  echo "The tuned build does not give the same results here; using the portable one." >&2
  echo "$PORTABLE_DIR"
fi
