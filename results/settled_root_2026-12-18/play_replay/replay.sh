#!/usr/bin/env bash
# Hand 10 of Play session p44af7ff43200 (2026-12-18 03:46): 40bb, live ante (1bb BB ante, posted after the blind, from
# the stack), seed 20261218, theta's thinking time 1 s; theta (button, 6s5d) limps, the human (big blind, 7c3s)
# checks, checks the flop 9h3d3c, theta bets 1bb, the human folds. The stored reviews came from a flop solve of 1 iteration (141 %
# of the pot): uniform 25 % frequencies, "in mix" with 9.9 bb and 19.7 bb of EV loss. Replayed with the stored
# settings and with others. Usage: [ONLY=it1500] replay.sh REPLAY_BIN OUT_DIR
set -euo pipefail
bin=$1 out=$2
mkdir -p "$out"
base='"stack_bb": 40, "ante": "live", "first_button": "human", "resolve": "resolve"'
variants=("it1:\"iterations\": 1" "t1000:\"time_ms\": 1000" "t10000:\"time_ms\": 10000" "it1500:\"iterations\": 1500")
for v in "${variants[@]}"; do
  name=${v%%:*} extra=${v#*:}
  if [ -n "${ONLY:-}" ] && [ "$ONLY" != "$name" ]; then continue; fi
  start=$(date +%s)
  "$bin" "{$base, $extra}" 20261218 10 check,check,fold > "$out/$name.json" 2> "$out/$name.log"
  echo "$name $(( $(date +%s) - start )) s"
done
