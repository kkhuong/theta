#!/usr/bin/env bash
# run.sh STDLIB_DIR: compiles the 3-way shader as C++ with the stand-in header of
# results/3way_icm_gpu_2026-12-24/metal_as_cpp (branch theta-3way-icm-gpu) and runs `tie` on main.cpp's plan.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); THETA=$(cd "$HERE/../../.." && pwd); W=$(mktemp -d)
S=$THETA/crates/theta-postflop/src
{ cat "$S/gpu_df.metal"; grep -v -e '^template \[\[host_name' -e '^typedef decltype' "$S/gpu_multiway.metal"; } > "$W/shader.h"
clang++ -std=c++20 -O1 -Wall -Wno-unknown-attributes -Wno-ignored-attributes -Wno-unused-function -Wno-unused-variable -DDF=1 \
  -DTHREAD_HEADER='<condition_variable>' -include thread -include cstring -I "$1" -I "$W" "$HERE/main.cpp" -o "$W/tie"
"$W/tie"
