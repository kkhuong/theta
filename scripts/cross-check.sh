#!/bin/bash
# `cargo check` theta for other targets from this machine, without their C toolchains.
#
#   scripts/cross-check.sh                                  every target below
#   scripts/cross-check.sh x86_64-pc-windows-msvc ...       just these
#   scripts/cross-check.sh --all-targets [targets...]       also the tests, examples and benches (catches a
#                                                           Unix-only call in a test before Windows CI does)
#
# Two dependencies compile C (rquickjs-sys: QuickJS; libmimalloc-sys: mimalloc). `cargo check` never
# links, so for a foreign target the C compiler is replaced by scripts/stub-cc.sh, which writes empty
# object files: the Rust code is still checked against the target's cfg (os, arch, pointer width, libc).
# A real build needs the target's toolchain (Docker for Linux: scripts/linux-test.sh; CI for Windows).
# Needs `rustup target add <target>` for each target. Prints one status line per target.
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
WHAT=()
if [ "${1:-}" = "--all-targets" ]; then WHAT=(--all-targets); shift; fi
TARGETS=("$@")
[ ${#TARGETS[@]} -eq 0 ] && TARGETS=(aarch64-apple-darwin x86_64-apple-darwin x86_64-unknown-linux-gnu
    aarch64-unknown-linux-gnu x86_64-unknown-freebsd x86_64-pc-windows-msvc x86_64-pc-windows-gnu)
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target-check}"
HOST="$(rustc -vV | sed -n 's/^host: //p')"
LOGDIR="${CARGO_TARGET_DIR}/cross-check-logs"
mkdir -p "$LOGDIR"
STUB="$ROOT/scripts/stub-cc.sh"
fail=0
for t in "${TARGETS[@]}"; do
  env_t="$(echo "$t" | tr 'a-z-' 'A-Z_')"
  low_t="$(echo "$t" | tr '-' '_')"
  extra=()
  if [ "$t" != "$HOST" ] && ! { [ "$(uname)" = Darwin ] && [[ "$t" == *-apple-darwin ]]; }; then
    # No compiler cache in front of the stub: sccache (a rustc-wrapper in ~/.cargo/config.toml) makes cc-rs
    # wrap the stub and take it for MSVC.
    extra=("CC_$low_t=$STUB" "CXX_$low_t=$STUB" "AR_$low_t=$STUB" "CFLAGS_$low_t=" "CARGO_TARGET_${env_t}_LINKER=$STUB" "RUSTC_WRAPPER=" "CARGO_BUILD_RUSTC_WRAPPER=")
  fi
  # rquickjs-sys ships pre-generated bindings for a list of targets; the others need its `bindgen`
  # feature (libclang, theta-script/Cargo.toml). FreeBSD is not on the list. Without that target's
  # headers here, bindgen reads the macOS SDK's libc headers: good enough to check, never to build.
  if [[ "$t" == *-freebsd || "$t" == *-openbsd || "$t" == *-netbsd ]] && [ "$(uname)" = Darwin ]; then
    extra+=("BINDGEN_EXTRA_CLANG_ARGS_$low_t=-I$(xcrun --show-sdk-path)/usr/include")
  fi
  if env ${extra[@]+"${extra[@]}"} cargo check --release --workspace ${WHAT[@]+"${WHAT[@]}"} --target "$t" > "$LOGDIR/$t.log" 2>&1; then
    echo "ok    $t ($(grep -c '^warning' "$LOGDIR/$t.log") warnings)"
  else
    echo "FAIL  $t (log: $LOGDIR/$t.log)"
    grep -E '^error' -A6 "$LOGDIR/$t.log" | head -20 | sed 's/^/      /'
    fail=1
  fi
done
exit $fail
