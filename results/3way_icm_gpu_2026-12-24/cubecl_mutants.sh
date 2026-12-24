#!/usr/bin/env bash
# Faults planted in the CubeCL kernel `pairs`, one at a time: gpu3_cubecl_pairs_terminals must fail on each. Edits the
# checkout it is given (a scratch worktree) and restores the file. cubecl_mutants.sh THETA_CHECKOUT; THETA_GPU3_DF=0 on
# software Vulkan.
set -uo pipefail
cd "$1"; F=crates/theta-postflop/src/gpu_multiway_cubecl/pairs.rs; K=$(mktemp); cp "$F" "$K"; missed=0
run() { THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu-cubecl --lib -- gpu3_cubecl_pairs_terminals --nocapture > "$K.txt" 2>&1; }
try() { # name, exact text, replacement
  FROM=$2 TO=$3 perl -0pe 'BEGIN{$n=0} $n += s/\Q$ENV{FROM}\E/$ENV{TO}/; END{exit($n==1?0:3)}' "$K" > "$F" || { echo "NOT APPLIED: $1"; missed=1; return; }
  if run; then echo "MISSED: $1"; missed=1
  elif grep -q "^error" "$K.txt" && ! grep -q "test result: FAILED" "$K.txt"; then echo "DOES NOT BUILD: $1"; missed=1
  else echo "caught: $1 ($(grep -m1 -oE '[a-z_]+: [0-9.e-]+, bar .*' "$K.txt"))"; fi
}
run && echo "the kernel as it is: passes" || { echo "the kernel as it is FAILS"; exit 1; }
try "a chunk of card 52 without the ones before it" "for i in 0..c {" "for i in 1..c {"
try "the total without the last chunk" "let all = radd(Df { hi: before.hi, lo: before.lo }, lds_mut(cs, kd * CHUNKS + c, df), df);" "let all = Df { hi: before.hi, lo: before.lo };"
try "h not given back to j's mass above c" "a1 = rjh;" "a1 = 0.0f32;"
try "{y, ho} not given back above h" "g = rjq;" "g = 0.0f32;"
try "ties count as below h" "if sc < s {" "if sc <= s {"
try "k's hand b itself not given back" "let own = reach_of(reach, rk, cidx[(cidk + cb) as usize]);" "let own = 0.0f32;"
try "the second pass over k's segments" "prefixes(tab, &mut ab, &mut cs, reach, seg, sego, segj, segj," "prefixes(tab, &mut ab, &mut cs, reach, seg, sego, segj, segk,"
cp "$K" "$F"
exit $missed
