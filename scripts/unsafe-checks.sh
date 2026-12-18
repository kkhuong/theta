#!/usr/bin/env bash
# The unsafe gate's heavy checks (docs/agents.md section 9): Miri and AddressSanitizer on the modules that hold
# `unsafe` sites (safety/unsafe_sites.toml).
#
#   scripts/unsafe-checks.sh FILE...          Miri and ASan for the modules of these files (the files with unsafe
#                                              sites; others are ignored)
#   scripts/unsafe-checks.sh --changed [BASE] the same for the files with unsafe sites changed since BASE's merge
#                                              base (default origin/main): what scripts/integrate.sh runs
#   scripts/unsafe-checks.sh --all            every module with unsafe sites
#   scripts/unsafe-checks.sh --asan-suite     the whole workspace's tests under AddressSanitizer (but theta-check,
#                                              which needs the network): the phase-end run
#   options: --miri-only, --asan-only
#
# Needs the nightly toolchain with Miri (`rustup toolchain install nightly --component miri`). Builds go to
# $CARGO_TARGET_DIR/miri (Miri's own) and $CARGO_TARGET_DIR/asan (nightly, -Zsanitizer=address, --cfg theta_asan:
# the arenas take their blocks from the allocator, which ASan tracks, instead of mapping them). Threads: at most
# CARGO_BUILD_JOBS (default 4) for builds and tests, so other slots keep their cores.
# Exit 1 when any run fails; a summary line per run.
set -uo pipefail
THETA=$(cd "$(dirname "$0")/.." && pwd)
cd "$THETA"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-4}
TARGET=${CARGO_TARGET_DIR:-$THETA/target}
HOST=$(rustc -vV | sed -n 's/^host: //p')
PY=$(command -v snake || command -v python3)
miri=1; asan=1; mode=files; base=origin/main; files=()
while [ $# -gt 0 ]; do
  case "$1" in
    --miri-only) asan=0 ;;
    --asan-only) miri=0 ;;
    --all) mode=all ;;
    --asan-suite) mode=suite ;;
    --changed) mode=changed; if [ $# -gt 1 ] && [ "${2#-}" = "$2" ]; then base=$2; shift; fi ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    *) files+=("$1") ;;
  esac
  shift
done

rc=0; summary=()
run() { # label, command...
  local label=$1; shift
  echo "== $label: $*"
  if "$@"; then summary+=("PASS  $label"); else summary+=("FAIL  $label"); rc=1; fi
}
miri_run() { CARGO_TARGET_DIR="$TARGET/miri" MIRIFLAGS="${MIRIFLAGS:-}" cargo +nightly miri test "$@"; }
# C dependencies (zstd, QuickJS, mimalloc) are built without ASan (cc-rs would add -fsanitize=address for the
# system clang, whose ASan runtime does not match Rust's: undefined ___asan_version_mismatch_check_apple_clang_*):
# the check is of theta's Rust code.
asan_run() {
  local hv; hv=$(echo "$HOST" | tr '-' '_')
  env CARGO_TARGET_DIR="$TARGET/asan" RUSTFLAGS="-Zsanitizer=address --cfg theta_asan" RUSTDOCFLAGS="-Zsanitizer=address" \
    "CFLAGS_$hv=-fno-sanitize=address" "CXXFLAGS_$hv=-fno-sanitize=address" \
    ASAN_OPTIONS="${ASAN_OPTIONS:-detect_leaks=0}" cargo +nightly test --target "$HOST" "$@"
}

if [ $mode = suite ]; then
  # The fast-test profile (optimised, debug assertions on): unoptimised solver tests under ASan take hours.
  run "asan suite" asan_run --profile fast-test --workspace --exclude theta-check --no-fail-fast -- --test-threads "$CARGO_BUILD_JOBS"
  printf '%s\n' "${summary[@]}"; exit $rc
fi
case $mode in
  all) files=($("$PY" scripts/check_unsafe.py list | cut -f1 | cut -d: -f1 | sort -u)) ;;
  changed) files=($("$PY" scripts/check_unsafe.py modules --base "$base")) ;;
esac
[ ${#files[@]} -gt 0 ] || { echo "no module with unsafe sites to check"; exit 0; }

# Each module's runs: crate | features | Miri test filters | ASan test filters (empty Miri: Miri cannot run it).
declare -a todo=()
for f in "${files[@]}"; do
  f=${f#theta/}
  case "$f" in
    crates/theta-postflop/src/gpu.rs)
      todo+=("theta-postflop|gpu||gpu::") ;;
    crates/theta-postflop/src/*)
      todo+=("theta-postflop|gpu-rt|arena simd:: gpu_rt:: fast::tests::showdown fast::tests::sweep|arena simd:: gpu_rt:: fast::tests::showdown fast::tests::sweep fast::tests::terminals") ;;
    crates/theta-preflop/src/native/mapped.rs)
      todo+=("theta-preflop||native::mapped::|native::mapped::") ;;
    crates/theta-runtime/src/*)
      todo+=("theta-runtime||os:: scoped::|os:: scoped::") ;;
    crates/theta-pio/src/os.rs)
      todo+=("theta-pio||os::|os::") ;;
    crates/theta-script/src/snapshot.rs)
      todo+=("theta-script||snapshot|snapshot") ;;
    crates/*)
      c=${f#crates/}; c=${c%%/*}; m=$(basename "$f" .rs)
      todo+=("$c||$m|$m") ;;
  esac
done
for spec in $(printf '%s\n' "${todo[@]}" | sort -u | tr ' ' '#'); do
  spec=${spec//#/ }
  IFS='|' read -r crate feats mfilt afilt <<< "$spec"
  fargs=(); [ -n "$feats" ] && fargs=(--features "$feats")
  if [ $miri = 1 ] && [ -n "$mfilt" ]; then
    # shellcheck disable=SC2086
    run "miri $crate ($mfilt)" miri_run -p "$crate" ${fargs[@]+"${fargs[@]}"} --lib -- $mfilt
  fi
  if [ $asan = 1 ] && [ -n "$afilt" ]; then
    # shellcheck disable=SC2086
    run "asan $crate ($afilt)" asan_run -p "$crate" ${fargs[@]+"${fargs[@]}"} --lib -- --test-threads "$CARGO_BUILD_JOBS" $afilt
  fi
done
printf '%s\n' "${summary[@]}"
exit $rc
