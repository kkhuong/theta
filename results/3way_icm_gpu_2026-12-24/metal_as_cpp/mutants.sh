#!/usr/bin/env bash
# Faults planted in the shader's `pairs` kernel, one at a time: the comparison with the CPU (run.sh) must fail on each.
# mutants.sh WORKDIR (with run.sh's dump in it)
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); SRC=$HERE/../../../crates/theta-postflop/src/gpu_multiway.metal
W=$1; missed=0
try() { # name, exact text, replacement
  FROM=$2 TO=$3 perl -0pe 'BEGIN{$n=0} $n += s/\Q$ENV{FROM}\E/$ENV{TO}/; END{exit($n==1?0:3)}' "$SRC" > "$W/mutant.metal" || { echo "NOT APPLIED: $1"; missed=1; return; }
  if MAIN_ONLY=1 "$HERE/run.sh" "$W" "$W/mutant.metal" > "$W/mutant.txt" 2>&1; then echo "MISSED: $1"; missed=1
  else r=$(grep -m1 -oE 'FAIL.*|error.*|a write past.*' "$W/mutant.txt"); echo "caught: $1 (${r:-it crashed})"; fi
}
try "h not given back to j's mass above c" "(rv(s > sc ? rjh : 0.0f) + rv(sq > sc ? rjq : 0.0f))" "rv(sq > sc ? rjq : 0.0f)"
try "{y, ho} not given back above c" "(rv(s > sc ? rjh : 0.0f) + rv(sq > sc ? rjq : 0.0f))" "rv(s > sc ? rjh : 0.0f)"
try "{y, ho} not given back tied with c" "(rv(s == sc ? rjh : 0.0f) + rv(sq == sc ? rjq : 0.0f))" "rv(s == sc ? rjh : 0.0f)"
try "{y, ho} not given back above h" "base - gey + rv(sq >= s ? rjq : 0.0f)" "base - gey"
try "ties count as below h" "if (sc < s) {" "if (sc <= s) {"
try "j's hands holding ho not taken out" "ld(hgt + kq * DF_W) - mo[2] +" "ld(hgt + kq * DF_W) +"
try "c = h kept" "gt = gt - mulf(mj[2], rkh);" ""
try "b = h not given back" "gt = gt + ld(hlt + jh * DF_W);" ""
try "k's hand b itself not given back" "mulf(c[1] + rv(reach_of(rk, cidk[cb])), w)" "mulf(c[1], w)"
try "j's hand c itself not given back" "m[1] + rv(reach_of(rj, cidj[ch]))" "m[1]"
try "the first pass's ranks of k in j for j in k" "rank + rofs[cx * 9 + j * 3 + k]" "rank + rofs[cx * 9 + k * 3 + j]"
try "a hand table one entry early" "hje = hgt + p.maxn * DF_W" "hje = hgt + (p.maxn - 1) * DF_W"
try "the class part dropped" "- sum(x2) + rv(out[h])" "- sum(x2)"
# (Added by the review: the strides of the slots, and faults of the ties and of the order's own weights.)
try "a pair slot shorter than the host's" "p.tabg * 4 + PTOT + p.maxn * 4) * DF_W" "p.tabg * 4 + PTOT + p.maxn * 3) * DF_W"
try "a pair slot longer than the host's" "p.tabg * 4 + PTOT + p.maxn * 4) * DF_W" "p.tabg * 4 + PTOT + p.maxn * 5) * DF_W"
try "h not given back tied with c" "(rv(s == sc ? rjh : 0.0f) + rv(sq == sc ? rjq : 0.0f))" "rv(sq == sc ? rjq : 0.0f)"
try "{y, ho} tied with h left out of the hands above" "sq >= s ? rjq" "sq > s ? rjq"
try "ties below h under the weight of order" "mulf(pgt - pge, lg) + mulf(peq, le)" "mulf(pgt - pge, lg) + mulf(peq, lg)"
try "the tied b = h not given back" "tie = tie + ld(heq + jh * DF_W);" ""
try "h not given back to the hands tied with it" "mj[1] = mj[1] + rv(rjh);" ""
try "the ranks of c's group read at h's" "(rkj + hg[ck.hgoff + kq] * 52)[ho]" "(rkj + hg[ci.hgoff + h] * 52)[ho]"
try "the snap 100 times as wide" "p.snap * W[4]" "100.0f * p.snap * W[4]"
exit $missed
