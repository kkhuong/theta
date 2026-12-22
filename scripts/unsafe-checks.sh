#!/usr/bin/env bash
# The unsafe gate's heavy checks (docs/agents.md section 9): Miri, AddressSanitizer and Kani on the modules that
# hold `unsafe` sites (safety/unsafe_sites.toml).
#
#   scripts/unsafe-checks.sh FILE...          Miri, ASan and Kani for the modules of these files (the files with
#                                              unsafe sites; others are ignored)
#   scripts/unsafe-checks.sh --changed [BASE] the same for the files with unsafe sites changed since BASE's merge
#                                              base (default origin/main): what scripts/integrate.sh runs
#   scripts/unsafe-checks.sh --all            every module with unsafe sites (Miri and ASan; Kani only with --kani)
#   scripts/unsafe-checks.sh --kani           every Kani harness (the light ones; --kani-heavy adds the heavy ones)
#   scripts/unsafe-checks.sh --kani-group G   the Kani harnesses of group G (a job of CI's `kani` matrix)
#   scripts/unsafe-checks.sh --asan-suite     the whole workspace's tests under AddressSanitizer (but theta-check,
#                                              which needs the network): the phase-end run
#   options: --miri-only, --asan-only, --kani-only, --no-kani, --kani-heavy, --kani-group G
#
# Kani (`cargo kani -Z stubbing -p CRATE --harness NAME`, -Z stubbing for the sweep scans' `#[kani::stub]`s; target
# folder $CARGO_TARGET_DIR/kani): one run per harness of the
# KANI_HARNESSES table below whose file is among the files checked (--changed, FILE...) or all of them (--kani),
# each under its own timeout (KANI_TIMEOUT minutes, default 20; the run counts as failed when it expires) and, on
# this machine, under the shared benchmark lock (scripts/bench.sh lock) so it never overlaps a timing run (not in CI,
# where CI=true). A heavy harness (over a minute on CI's runner, up to 8: results/unsafe_gate_2026-12-17) runs only
# with --kani-heavy; CI (kani.yml) passes it. Without Kani installed
# (~/.kani, `cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup`) the Kani runs are skipped
# with a notice, not failed (in CI, CI=true, they fail). Each run's summary line ends with its time in seconds.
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
miri=1; asan=1; kani=1; kani_heavy=0; kani_group=; mode=files; base=origin/main; files=()
KANI_TIMEOUT=${KANI_TIMEOUT:-20}
# Kani harnesses: name|crate|file (from theta/)|heavy (1: locally only with --kani-heavy: over a minute on CI, so
# not in integrate.sh's --changed runs on the Mac; CI runs every harness)|group (a CI job of ci.yml's `kani`
# matrix, .github/workflows/kani.yml, runs one group: --kani-group). Keep in step with the `#[kani::proof]` functions
# and the `kani` fields of safety/unsafe_sites.toml. Split 2026-12-22 into harnesses that each prove one property over
# a small bounded input (what each proves and its bounds: the doc comments of the `proofs` modules of arena.rs and
# sweep.rs); the four end-to-end harnesses before them ran out of memory on the Mac or past 60 minutes on CI.
KANI_HARNESSES=(
  "arena_row_stays_in_its_block|theta-postflop|crates/theta-postflop/src/arena.rs|0|arena"
  "arena_rows_do_not_overlap|theta-postflop|crates/theta-postflop/src/arena.rs|1|arena"
  "arena_spill_block_holds_its_row|theta-postflop|crates/theta-postflop/src/arena.rs|0|arena"
  "node_boxes_are_aligned_and_in_their_chunk|theta-postflop|crates/theta-postflop/src/arena.rs|0|node-arena"
  "node_seq_is_aligned_and_in_its_chunk|theta-postflop|crates/theta-postflop/src/arena.rs|1|node-arena"
  "sweep_add_stays_in_bounds|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-reads"
  "sweep_minus_cards_stays_in_bounds|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-reads"
  "sweep_scans_stay_in_bounds_1v1|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-scans"
  "sweep_scans_stay_in_bounds_1v2|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-scans"
  "sweep_scans_stay_in_bounds_1v3|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-scans"
  "sweep_scans_stay_in_bounds_2v1|theta-postflop|crates/theta-postflop/src/sweep.rs|1|sweep-scans"
  "sweep_scans_stay_in_bounds_2v2|theta-postflop|crates/theta-postflop/src/sweep.rs|1|sweep-scans"
  "sweep_scans_stay_in_bounds_2v3|theta-postflop|crates/theta-postflop/src/sweep.rs|1|sweep-scans"
  "sweep_scans_stay_in_bounds_3v1|theta-postflop|crates/theta-postflop/src/sweep.rs|1|sweep-scans"
  "sweep_scans_stay_in_bounds_3v2|theta-postflop|crates/theta-postflop/src/sweep.rs|1|sweep-scans"
  "sweep_scans_stay_in_bounds_3v3|theta-postflop|crates/theta-postflop/src/sweep.rs|1|sweep-scans"
  "sweep_values_stay_in_bounds_1v1|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_1v2|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_1v3|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_2v1|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_2v2|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_2v3|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_3v1|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_3v2|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
  "sweep_values_stay_in_bounds_3v3|theta-postflop|crates/theta-postflop/src/sweep.rs|0|sweep-values"
)
while [ $# -gt 0 ]; do
  case "$1" in
    --miri-only) asan=0; kani=0 ;;
    --asan-only) miri=0; kani=0 ;;
    --kani-only) miri=0; asan=0 ;;
    --no-kani) kani=0 ;;
    --kani-heavy) kani_heavy=1 ;;
    --kani-group) kani_group=$2; mode=kani; miri=0; asan=0; shift ;;
    --kani) mode=kani; miri=0; asan=0 ;;
    --all) mode=all; kani=0 ;;
    --asan-suite) mode=suite; kani=0 ;;
    --changed) mode=changed; if [ $# -gt 1 ] && [ "${2#-}" = "$2" ]; then base=$2; shift; fi ;;
    -h|--help) sed -n '2,30p' "$0"; exit 0 ;;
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

# Kani: one harness under a timeout (perl: the child leads its own process group, which is killed when the time is up,
# so CBMC dies with cargo-kani; exit 124 on a timeout) and, here, the benchmark lock.
kani_available() { [ -d "$HOME/.kani" ] && command -v cargo-kani >/dev/null 2>&1; }
kani_run() { # name crate
  local name=$1 crate=$2 lock=()
  if [ -z "${CI:-}" ] && [ -x scripts/bench.sh ]; then lock=(scripts/bench.sh lock --quiet --); fi
  ${lock[@]+"${lock[@]}"} perl -e '
    my $t = shift; my $to = 0; my $p = fork;
    if (!$p) { setpgrp(0, 0); exec @ARGV or die "exec: $!"; }
    $SIG{ALRM} = sub { $to = 1; kill "TERM", -$p; sleep 5; kill "KILL", -$p; };
    alarm $t; my $w;
    do { $w = waitpid($p, 0) } while ($w < 0 && $!{EINTR});
    my $st = $?; alarm 0;
    if ($to) { print STDERR "kani: timed out after ", $t / 60, " min\n"; exit 124; }
    exit($st >> 8);' $((KANI_TIMEOUT * 60)) \
    env CARGO_TARGET_DIR="$TARGET/kani" cargo kani -Z stubbing -p "$crate" --harness "$name"
}
# Runs the harnesses of the KANI_HARNESSES table that match: all (mode kani) or those whose file is in "$@".
kani_pass() {
  [ $kani = 1 ] || return 0
  local entry name crate file heavy group f hit hits=0 skipped=()
  if ! kani_available; then
    if [ -n "${CI:-}" ]; then summary+=("FAIL  kani: not installed"); rc=1; return 0; fi
    echo "notice: Kani is not installed (~/.kani, cargo-kani): Kani runs skipped (cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup)"
    return 0
  fi
  for entry in "${KANI_HARNESSES[@]}"; do
    IFS='|' read -r name crate file heavy group <<< "$entry"
    [ -z "$kani_group" ] || [ "$group" = "$kani_group" ] || continue
    hit=0
    if [ $mode = kani ]; then hit=1; else for f in "$@"; do [ "${f#theta/}" = "$file" ] && hit=1; done; fi
    [ $hit = 1 ] || continue
    if [ "$heavy" = 1 ] && [ $kani_heavy = 0 ]; then skipped+=("$name"); continue; fi
    local t0=$SECONDS
    run "kani $name (timeout ${KANI_TIMEOUT} min)" kani_run "$name" "$crate"
    summary[${#summary[@]}-1]="${summary[${#summary[@]}-1]} ($((SECONDS - t0)) s)"
    hits=$((hits + 1))
  done
  if [ -n "$kani_group" ] && [ "${hits:-0}" = 0 ] && [ ${#skipped[@]} -eq 0 ]; then
    summary+=("FAIL  kani group $kani_group: no such group"); rc=1
  fi
  [ ${#skipped[@]} -eq 0 ] || echo "notice: heavy Kani harnesses not run (--kani-heavy): ${skipped[*]}"
}

if [ $mode = kani ]; then
  kani_pass
  [ ${#summary[@]} -eq 0 ] || printf '%s\n' "${summary[@]}"; exit $rc
fi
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
      # Metal: macOS only (the module is cfg(target_os = "macos")); Linux has nothing to run.
      [ "$(uname -s)" = Darwin ] || { echo "skipping $f (Metal, macOS only)"; continue; }
      todo+=("theta-postflop|gpu||gpu::") ;;
    crates/theta-postflop/src/gpu_subtree.rs)
      # The subtree-major Metal kernel and its routing (gpu_kernel): macOS only, as gpu.rs.
      [ "$(uname -s)" = Darwin ] || { echo "skipping $f (Metal, macOS only)"; continue; }
      todo+=("theta-postflop|gpu||gpu_subtree:: gpu_kernel:: gpu_split::") ;;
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
kani_pass "${files[@]}"
printf '%s\n' "${summary[@]}"
exit $rc
