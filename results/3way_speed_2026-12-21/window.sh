#!/bin/bash
# Wall time of turn_srp3 on every core, main against the branch: window.sh BASE_BIN NEW_BIN OUT.tsv [PAIRS].
# Alternating order, fresh processes; load before each run, wall s, CPU s and involuntary context switches (how much
# other work disturbed the run). Run it under scripts/bench.sh lock.
set -eu
R=$(cd "$(dirname "$0")" && pwd); B=$1; N=$2; O=$3; export THETA_CACHE=off THETA_TUNE=off
TMP=$(mktemp); trap 'rm -f "$TMP"' EXIT; : > "$O"
for r in $(seq "${4:-6}"); do
  L="base new"; [ $((r % 2)) = 0 ] && L="new base"
  for s in $L; do
    [ $s = base ] && b=$B || b=$N
    l=$(sysctl -n vm.loadavg | awk '{print $2}')
    /usr/bin/time -l "$b" --json call postflop_solve_multiway "@$R/inputs/turn_srp3.json" 2> "$TMP" > /dev/null
    awk -v p="$r	$s	turn_srp3	$l" '/ real /{w=$1;c=$3+$5}/involuntary context/{i=$1}END{print p"\t"w"\t"c"\t"i}' "$TMP" >> "$O"
  done
done
