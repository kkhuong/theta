#!/usr/bin/env bash
# The 3-way Metal shader's terminal kernels compiled as C++ (metal_stdlib here is a stand-in) and run against the CPU
# engine: run.sh [WORKDIR] [SHADER]. Needs clang++ (C++20) and a build of the tests with a GPU feature. NOT a Metal test:
# Apple's compiler and GPUs are untouched. MAIN_ONLY=1 reuses WORKDIR's dumps. MARG=0 or 1: only without or only with
# bunching (dump.bin, dump.bin.bunched); both by default.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../../.." && pwd)
W=${1:-$(mktemp -d)}; SHADER=${2:-$THETA/crates/theta-postflop/src/gpu_multiway.metal}
mkdir -p "$W"
if [ "${MAIN_ONLY:-0}" != 1 ]; then
  (cd "$THETA" && THETA_TWIN_DUMP="$W/dump.bin" cargo test --profile fast-test -p theta-postflop --features gpu-cubecl --lib -- \
    gpu3_dump_for_the_metal_twin --ignored)
fi
# <thread> must be read before `thread` becomes nothing; Metal's named instantiations are not C++.
{ cat "$THETA/crates/theta-postflop/src/gpu_df.metal"; grep -v -e '^template \[\[host_name' -e '^typedef decltype' "$SHADER"; } > "$W/shader.h"
fail=0
for marg in ${MARG:-0 1}; do for df in 1 0; do
  dump="$W/dump.bin"; [ $marg = 1 ] && dump="$dump.bunched"
  clang++ -std=c++20 -O2 -pthread -ffp-contract=off -Wall -Wextra -Wno-unknown-attributes -Wno-ignored-attributes -Wno-unused-parameter \
    -Wno-unused-function -Wno-unused-variable -DDF=$df -DMARG=$marg -DTHREAD_HEADER='<condition_variable>' -include thread -include cstring -I "$HERE" -I "$W" "$HERE/main.cpp" -o "$W/twin$df"
  for tn in 1 7; do "$W/twin$df" "$dump" $tn || fail=1; done
done; done
exit $fail
