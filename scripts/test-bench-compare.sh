#!/bin/bash
# Dry run of the nightly's pass/fail rule (bench.sh compare --warn-perf): a speed or memory regression only warns
# (exit 0, WARN-TIME / WARN-MEMORY printed), a changed answer fails (exit 1). Needs no build and no benchmark run:
# it writes two tiny summary.tsv folders. Also checks the plain mode still fails on speed.
#
#   scripts/test-bench-compare.sh
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mk() { # DIR WALL RSS FP : one case "river"
  mkdir -p "$1"
  printf 'case\treps\twall\tcpu\trss\tx\ty\tfp\tstable\nriver\t3\t%s\t%s\t%s\t0\t0\t%s\tyes\n' "$2" "$2" "$3" "$4" > "$1/summary.tsv"
}
fails=0
check() { # NAME EXPECTED_RC EXPECTED_TEXT ARGS...
  local name=$1 want=$2 text=$3; shift 3
  out=$(bash "$ROOT/scripts/bench.sh" compare "$@" 2>&1); rc=$?
  if [ "$rc" = "$want" ] && echo "$out" | grep -q -- "$text"; then echo "ok   $name (exit $rc)"
  else echo "FAIL $name: exit $rc (want $want), want text '$text'"; echo "$out" | sed 's/^/     /'; fails=$((fails + 1)); fi
}
mk "$T/base" 10.0 500.0 aaaa
mk "$T/slow" 12.0 500.0 aaaa      # 20 % slower, same answer
mk "$T/fat" 10.0 600.0 aaaa       # 20 % more memory, same answer
mk "$T/wrong" 10.0 500.0 bbbb     # changed answer
mk "$T/wrongslow" 12.0 500.0 bbbb # both
check "speed regression warns"        0 'WARN-TIME'   --warn-perf "$T/base" "$T/slow"
check "memory regression warns"       0 'WARN-MEMORY' --warn-perf "$T/base" "$T/fat"
check "warning is counted"            0 '1 case(s) WARNING' --warn-perf "$T/base" "$T/slow"
check "answer change fails"           1 'FINGERPRINT' --warn-perf "$T/base" "$T/wrong"
check "answer change + slow fails"    1 'WARN-TIME'   --warn-perf "$T/base" "$T/wrongslow"
check "same run is clean"             0 '0 case(s) FAILED' --warn-perf "$T/base" "$T/base"
check "plain mode still fails on speed" 1 'TIME'      "$T/base" "$T/slow"
[ $fails = 0 ] && echo "all passed" || { echo "$fails failed"; exit 1; }
