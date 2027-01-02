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
#   scripts/unsafe-checks.sh --kani-harness NAME  these Kani harnesses (repeatable; what each CI job of kani.yml runs)
#   scripts/unsafe-checks.sh --asan-suite     the whole workspace's tests under AddressSanitizer (but theta-check,
#                                              which needs the network): the phase-end run. In groups of ASAN_GROUP test files
#                                              (default 25), whose programs are deleted once they ran: all 373 at once filled a
#                                              hosted Mac's disk while linking. (The examples, no tests, are not built.)
#   options: --miri-only, --asan-only, --kani-only, --no-kani, --kani-heavy, --kani-jobs N
#
# Kani: the harnesses, the code each covers and its CI time are in safety/kani_harnesses.toml (scripts/kani_plan.py).
# Which run: all (--kani), those named (--kani-harness), those whose covered code changed since BASE (--changed: by
# item, so a change to a function no harness runs skips Kani), or those covering one of the FILEs. All of a crate's
# in one `cargo kani -Z stubbing -Z function-contracts -p CRATE --exact --harness PATH...` (one build; target folder
# $CARGO_TARGET_DIR/kani), KANI_JOBS provers at a time (--kani-jobs; default 4), each harness under its own timeout
# (KANI_TIMEOUT minutes, default 20, `--harness-timeout`: it counts as failed when it expires) and, on this machine,
# the whole run under the shared benchmark lock (scripts/bench.sh lock) so it never overlaps a timing run (not in CI,
# where CI=true). A heavy harness (over a minute on CI's runner: safety/kani_harnesses.toml) runs only with
# --kani-heavy or by name; CI passes the names. Without Kani installed (~/.kani, `cargo install --locked
# kani-verifier --version 0.68.0 && cargo kani setup`) the Kani runs are skipped with a notice, not failed (in CI,
# CI=true, they fail). A summary line per harness ends with its proof time in seconds. KANI_SOLVER overrides each
# harness's SAT solver (the `#[kani::solver]` pins: results/kani_speed_2026-12-22).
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
PY=$(for p in snake python3 python; do "$p" -c '' 2> /dev/null && { echo "$p"; break; }; done)
miri=1; asan=1; kani=1; kani_heavy=0; mode=files; base=origin/main; files=()
KANI_TIMEOUT=${KANI_TIMEOUT:-20}
KANI_JOBS=${KANI_JOBS:-4}
kani_names=()
while [ $# -gt 0 ]; do
  case "$1" in
    --miri-only) asan=0; kani=0 ;;
    --asan-only) miri=0; kani=0 ;;
    --kani-only) miri=0; asan=0 ;;
    --no-kani) kani=0 ;;
    --kani-heavy) kani_heavy=1 ;;
    --kani-harness) kani_names+=("$2"); mode=kani; miri=0; asan=0; shift ;;
    --kani-jobs) KANI_JOBS=$2; shift ;;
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
# The run with `$cpu` (processor features, or empty) added to the build's flags.
env_cpu() { CPU_FLAGS="${cpu:+-C target-feature=$cpu}" "$@"; }
miri_run() { RUSTFLAGS="${RUSTFLAGS:-}${CPU_FLAGS:+ $CPU_FLAGS}" CARGO_TARGET_DIR="$TARGET/miri" MIRIFLAGS="${MIRIFLAGS:-}" cargo +nightly miri test "$@"; }
# C dependencies (zstd, QuickJS, mimalloc) are built without ASan (cc-rs would add -fsanitize=address for the
# system clang, whose ASan runtime does not match Rust's: undefined ___asan_version_mismatch_check_apple_clang_*):
# the check is of theta's Rust code.
asan_run() { asan_cargo test "$@"; }
asan_cargo() { # command, arguments...
  local command=$1; shift
  local hv; hv=$(echo "$HOST" | tr '-' '_')
  env CARGO_TARGET_DIR="$TARGET/asan" RUSTFLAGS="-Zsanitizer=address --cfg theta_asan${CPU_FLAGS:+ $CPU_FLAGS}" RUSTDOCFLAGS="-Zsanitizer=address" \
    "CFLAGS_$hv=-fno-sanitize=address" "CXXFLAGS_$hv=-fno-sanitize=address" \
    ASAN_OPTIONS="${ASAN_OPTIONS:-detect_leaks=0}" cargo +nightly "$command" --target "$HOST" "$@"
}

# One group of the suite's test programs under ASan, and what it linked deleted. (Cargo names each as it starts it: "Running tests/x.rs (PATH)".)
asan_group() { # cargo test's arguments for the group...
  local log code program
  log=$(mktemp "${TMPDIR:-/tmp}/asan.XXXXXX")
  asan_run --color never --profile fast-test --workspace --exclude theta-check --no-fail-fast "$@" -- --test-threads "$CARGO_BUILD_JOBS" 2>&1 | tee "$log"
  code=$?
  while IFS= read -r program; do rm -f "$program"; done < <(sed -n 's/^ *Running .* (\(.*\))$/\1/p' "$log")
  rm -f "$log"
  return $code
}

# Kani: the selected harnesses of each crate in one cargo-kani run (one build, KANI_JOBS provers at a time, terse
# output parsed by scripts/kani_plan.py report) and, here, under the benchmark lock.
kani_available() { [ -d "$HOME/.kani" ] && command -v cargo-kani >/dev/null 2>&1; }
kani_run() { # crate log path...
  local crate=$1 log=$2 lock=() hargs=() p; shift 2
  for p in "$@"; do hargs+=(--harness "$p"); done
  # KANI_SOLVER (cadical, kissat, minisat): every harness with that SAT solver, over its `#[kani::solver]` (timings).
  [ -z "${KANI_SOLVER:-}" ] || hargs+=(--solver "$KANI_SOLVER")
  # The plain lock (waits for a timing run, never refused by day); `lock --quiet` is for timings only, and outside
  # the night window it refuses (exit 4): every harness then failed "not run" in a daytime train (2026-12-22).
  if [ -z "${CI:-}" ] && [ -x scripts/bench.sh ]; then lock=(scripts/bench.sh lock --); fi
  ${lock[@]+"${lock[@]}"} env CARGO_TARGET_DIR="$TARGET/kani" cargo kani -Z stubbing -Z function-contracts -Z unstable-options \
    -p "$crate" --exact "${hargs[@]}" -j "$KANI_JOBS" --output-format terse --harness-timeout "${KANI_TIMEOUT}m" 2>&1 | tee "$log"
}
# Runs the selected harnesses: all (mode kani, or the names given), those whose covered code changed since $base
# (mode changed), or those covering one of the files in "$@".
kani_pass() {
  [ $kani = 1 ] || return 0
  local sel=() n=() list crate name c path log t0 line light=--light
  if ! kani_available; then
    if [ -n "${CI:-}" ]; then summary+=("FAIL  kani: not installed"); rc=1; return 0; fi
    echo "notice: Kani is not installed (~/.kani, cargo-kani): Kani runs skipped (cargo install --locked kani-verifier --version 0.68.0 && cargo kani setup)"
    return 0
  fi
  [ $kani_heavy = 0 ] || light=
  case $mode in
    kani) list=$("$PY" scripts/kani_plan.py list --all $light) ;;
    changed) list=$("$PY" scripts/kani_plan.py list --base "$base" $light) ;;
    *) [ $# -gt 0 ] || return 0; list=$("$PY" scripts/kani_plan.py list $light --files "$@") ;;
  esac
  if [ ${#kani_names[@]} -gt 0 ]; then
    list=$("$PY" scripts/kani_plan.py list --all)
    for name in "${kani_names[@]}"; do
      grep -qx "$name" <<< "$(cut -f1 <<< "$list")" || { summary+=("FAIL  kani $name: no such harness (safety/kani_harnesses.toml)"); rc=1; }
    done
    list=$(printf '%s\n' "$list" | awk -F'\t' -v want=" ${kani_names[*]} " 'index(want, " " $1 " ")')
  fi
  [ -n "$list" ] || { echo "kani: no harness covers what changed"; return 0; }
  for crate in $(printf '%s\n' "$list" | cut -f2 | sort -u); do
    sel=(); n=()
    while IFS=$'\t' read -r name c path _; do
      [ "$c" = "$crate" ] || continue
      sel+=("$path"); n+=("$name")
    done <<< "$list"
    log=$(mktemp "${TMPDIR:-/tmp}/kani.XXXXXX")
    echo "== kani $crate: ${#sel[@]} harnesses, $KANI_JOBS at a time (timeout ${KANI_TIMEOUT} min each)"
    t0=$SECONDS
    kani_run "$crate" "$log" "${sel[@]}"
    while IFS= read -r line; do
      summary+=("$line")
      case $line in FAIL*) rc=1 ;; esac
    done < <("$PY" scripts/kani_plan.py report "$log" "${n[@]}")
    echo "== kani $crate: $((SECONDS - t0)) s"
    rm -f "$log"
  done
}

if [ $mode = kani ]; then
  kani_pass
  [ ${#summary[@]} -eq 0 ] || printf '%s\n' "${summary[@]}"; exit $rc
fi
if [ $mode = suite ]; then
  # The fast-test profile (optimised, debug assertions on): unoptimised solver tests under ASan take hours.
  # (The programs first, and kept: tests of one crate start those of another.)
  run "asan programs" asan_cargo build --profile fast-test --workspace --exclude theta-check --bins
  groups=$(node scripts/ci-part.mjs --groups "${ASAN_GROUP:-25}") || { echo "FAIL  asan suite: its groups (scripts/ci-part.mjs --groups)"; exit 1; }
  count=$(wc -l <<< "$groups"); number=0
  while read -r -a group <&3; do
    number=$((number + 1))
    run "asan suite $((number))/$((count))" asan_group "${group[@]}"
  done 3<<< "$groups"
  printf '%s\n' "${summary[@]}"; exit $rc
fi
case $mode in
  all) files=($("$PY" scripts/check_unsafe.py list | cut -f1 | cut -d: -f1 | sort -u)) ;;
  changed) files=($("$PY" scripts/check_unsafe.py modules --base "$base")) ;;
esac
if [ ${#files[@]} -eq 0 ]; then
  echo "no module with unsafe sites to check"
  [ $mode = changed ] || exit 0
  kani_pass
  [ ${#summary[@]} -eq 0 ] || printf '%s\n' "${summary[@]}"
  exit $rc
fi

# Each module's runs: crate | features | Miri test filters | ASan test filters (empty Miri: Miri cannot run it) |
# processor features to build with (`-C target-feature`; empty: the target's own).
declare -a todo=()
for f in "${files[@]}"; do
  f=${f#theta/}
  case "$f" in
    crates/theta-postflop/src/gpu.rs)
      # Metal: macOS only (the module is cfg(target_os = "macos")); Linux has nothing to run.
      [ "$(uname -s)" = Darwin ] || { echo "skipping $f (Metal, macOS only)"; continue; }
      # gpu.rs's safe layer (Shared, Pass, Bind) is the 3-way kernel's: its tests too (gpu_multiway, _check, _plan).
      todo+=("theta-postflop|gpu||gpu:: gpu_multiway") ;;
    crates/theta-postflop/src/gpu_subtree.rs)
      # The subtree-major Metal kernel and its routing (gpu_kernel): macOS only, as gpu.rs.
      [ "$(uname -s)" = Darwin ] || { echo "skipping $f (Metal, macOS only)"; continue; }
      todo+=("theta-postflop|gpu||gpu_subtree:: gpu_kernel:: gpu_split::") ;;
    crates/theta-postflop/src/simd.rs)
      # The lanes' AVX module is compiled only into builds with AVX: a second run of its test, with it.
      [ "$(uname -m)" != x86_64 ] || todo+=("theta-postflop||simd::tests::vector|simd::tests::vector river::tests::|+avx")
      todo+=("theta-postflop||arena simd:: fast::tests::showdown fast::tests::sweep|arena simd:: fast::tests::showdown fast::tests::sweep fast::tests::terminals") ;;
    crates/theta-postflop/src/*)
      todo+=("theta-postflop||arena simd:: fast::tests::showdown fast::tests::sweep|arena simd:: fast::tests::showdown fast::tests::sweep fast::tests::terminals") ;;
    crates/theta-preflop/src/native/mapped.rs)
      todo+=("theta-preflop||native::mapped::|native::mapped::") ;;
    crates/theta-preflop/src/*/metal.rs)
      # The preflop Metal kernels (nash_gpu, mc_gpu, fgs::gpu): macOS only, as gpu.rs. By its file name alone ("metal") a module here also
      # picked the tests that compile a Metal source as C++, on Linux too: Miri can neither make their folder nor start the
      # compiler (nightly 2026-12-25). Those tests hold no unsafe code of these modules and run in the ordinary suites.
      [ "$(uname -s)" = Darwin ] || { echo "skipping $f (Metal, macOS only)"; continue; }
      todo+=("theta-preflop|gpu||metal:: nash_gpu::tests::metal nash_gpu::tests::locked_solves_on_metal") ;;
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
  IFS='|' read -r crate feats mfilt afilt cpu <<< "$spec"
  fargs=(); [ -n "$feats" ] && fargs=(--features "$feats")
  if [ $miri = 1 ] && [ -n "$mfilt" ]; then
    # shellcheck disable=SC2086
    run "miri $crate ($mfilt)${cpu:+ $cpu}" env_cpu miri_run -p "$crate" ${fargs[@]+"${fargs[@]}"} --lib -- $mfilt
  fi
  if [ $asan = 1 ] && [ -n "$afilt" ]; then
    # (--nocapture: a failed test says why at once, not after the last one, which a time limit may cut off.)
    # shellcheck disable=SC2086
    run "asan $crate ($afilt)${cpu:+ $cpu}" env_cpu asan_run -p "$crate" ${fargs[@]+"${fargs[@]}"} --lib -- --nocapture --test-threads "$CARGO_BUILD_JOBS" $afilt
  fi
done
kani_pass "${files[@]}"
printf '%s\n' "${summary[@]}"
exit $rc
