#!/bin/bash
# check.sh DIR STEPS [JOBS]: every launch captured in DIR, run on the host by `interp` (STEPS instructions per launch and order).
#
# Before it (a throw-away tree: the patches are not for a commit):
#   1. copy cubecl-wgpu 0.11.4 from cargo's registry, `patch -p1 < capture_cubecl_wgpu.patch` in it, and name the copy under
#      [patch.crates-io] in a cargo config; `git apply dump_build.patch` (from the repository's root: the tests on wgpu's WGSL route);
#   2. cargo --config THAT test --offline --profile fast-test -p theta-postflop --features gpu-cubecl --lib --no-run
#   3. CAPTURE=DIR THETA_GPU_TEST=1 WGPU_BACKEND=vulkan THETA_CACHE=off THETA_TUNE=off TEST_BINARY cut_and_flat_keep --test-threads 1
#   4. build `conv` and `interp` (cargo build --release in each).
# DXC: the command that runs DXC 1.8.2502.8 (NuGet Microsoft.Direct3D.DXC; under Wine it needs an empty environment, `env -i`).
X=$(cd "$(dirname "$0")" && pwd); export CONV=${CONV:-$X/conv/target/release/conv} INTERP=${INTERP:-$X/interp/target/release/interp} STEPS=$2
cd "$1" && [ -n "$2" ] && [ -n "$DXC" ] || { echo "check.sh DIR STEPS [JOBS], with DXC set"; exit 2; }
for w in *.wgsl; do n=${w%.wgsl}; [ -f "$n.ll" ] && continue
  ls -d *."$n" >/dev/null 2>&1 || continue
  e=$("$CONV" "$w" "$n.hlsl" 2>"$n.err" | tail -1); [ -n "$e" ] || { echo "$n: not converted: $(head -3 "$n.err" | tr '\n' ' ')"; continue; }
  timeout 300 $DXC -E "$e" -T cs_6_6 -HV 2018 -no-warnings -Ges -Fo "$n.dxil" -Fc "$n.ll" "$n.hlsl" > "$n.err" 2>&1 || { echo "$n: dxc: $(head -2 "$n.err")"; rm -f "$n.ll"; }
done
one() { n=$1; k=${n#*.}; [ -f "$k.ll" ] && [ -f "$n/0.b" ] || return 0; [ -s "$n.out" ] && return 0; timeout 400 nice "$INTERP" "$k.ll" "$n" "$STEPS" > "$n.out" 2>&1 || echo "$n: not finished: $(tail -2 "$n.out" | head -c 300)" >> failed; }
export -f one
ls -d [0-9]*/ | tr -d / | xargs -P "${3:-2}" -I{} bash -c 'one {}'
echo "$(ls [0-9]*.out | wc -l) launches, $(grep -L 'orders agree' [0-9]*.out | wc -l) whose orders disagree or did not finish; findings:"
grep -h FOUND [0-9]*.out | sed 's/FOUND [0-9]*x//' | cut -c1-200 | sort | uniq -c; cat failed 2>/dev/null
