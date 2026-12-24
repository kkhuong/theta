#!/bin/bash
# No wgpu in a Mac build (the owner 2026-12-24: on macOS Theta's GPU routes are its native Metal kernels and CubeCL's own
# Metal runtime; results/mac_no_wgsl_2026-12-24). A cargo feature applies to every system, so one `cubecl/wgpu` in a
# [features] table would put the WGSL route back without a word: this asks cargo what each Mac target links with every
# GPU feature on, and that Linux and Windows link wgpu with the SPIR-V compiler (Vulkan never runs WGSL). Builds nothing; runs anywhere cargo does.
#
#   scripts/check-mac-gpu.sh               what each target links (seconds)
#   scripts/check-mac-gpu.sh --type-check  then the Mac GPU build type-checked, tests included, from any system (a WGSL
#                                          test without its `cfg(not(target_os = "macos"))` fails here: no other CI job
#                                          builds a Mac with GPU features). C compilers are replaced by scripts/stub-cc.sh,
#                                          as in cross-check.sh. Needs `rustup target add aarch64-apple-darwin`.
set -euo pipefail
cd "$(dirname "$0")/.."
FEATURES=gpu,gpu-cubecl,gpu-cubecl-metal
fail=0
linked() { # target -> the wgpu crates in the programs that solve
  cargo tree --locked -p theta-cli -p theta-server --features "$FEATURES" --target "$1" -e normal --prefix none --format '{p}' \
    | awk '/^(cubecl-wgpu|cubecl-spirv|wgpu|wgpu-core|wgpu-hal|naga) /{print $1}' | sort -u | tr '\n' ' '
}
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  got=$(linked "$t")
  if [ -n "$got" ]; then echo "FAIL  $t links $got(CubeCL's runtime belongs in the target tables of Cargo.toml, not in a feature)"; fail=1
  else echo "ok    $t: no wgpu"; fi
done
for t in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc; do
  got=$(linked "$t") # (on a line of its own: a cargo that fails stops the script here, with cargo's own words)
  case " $got" in
    *" cubecl-spirv cubecl-wgpu "*) echo "ok    $t: CubeCL's wgpu runtime with the SPIR-V compiler" ;;
    *) echo "FAIL  $t: CubeCL's wgpu runtime or its SPIR-V compiler is missing"; fail=1 ;;
  esac
done
if [ "${1:-}" = --type-check ] && [ $fail = 0 ]; then
  t=aarch64-apple-darwin
  if [ "$(uname)" != Darwin ]; then
    stub="$PWD/scripts/stub-cc.sh"
    export CC_aarch64_apple_darwin="$stub" CXX_aarch64_apple_darwin="$stub" AR_aarch64_apple_darwin="$stub" RUSTC_WRAPPER=
  fi
  cargo check --locked --all-targets -p theta-postflop -p theta-preflop -p theta-study -p theta-api -p theta-cli \
    --features theta-cli/gpu,theta-cli/gpu-cubecl --target "$t" || { echo "FAIL  $t: the GPU build does not type-check"; fail=1; }
  [ $fail = 0 ] && echo "ok    $t: the GPU build type-checks, tests included"
fi
exit $fail
