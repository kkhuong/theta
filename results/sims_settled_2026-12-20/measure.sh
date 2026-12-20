#!/usr/bin/env bash
# Timings and strategy differences of the early (settled) stop vs the full target (README "Measurement").
# Run on a quiet machine in the night window:
#   scripts/bench.sh lock --quiet -- bash results/sims_settled_2026-12-20/measure.sh EVAL_BIN OUT_DIR
# EVAL_BIN: a release build of theta-api's example sims_settled_eval. THETA_TUNE=off: no background tuning run (the
# speed settings as saved; both sides the same), THETA_CACHE=off: every solve solves.
set -euo pipefail
eval_bin=$1 out=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
export THETA_TUNE=off THETA_CACHE=off
snake "$here/spots.sn" "$out/small.json" toy_turn,turn_k72r4,river_k72r49,3bp_a94r
snake "$here/spots.sn" "$out/srp.json" srp_k72r
snake "$here/spots.sn" "$out/big.json" big_menu
date; uptime
"$eval_bin" "$out/small.json" "$out/small.out.json" 0.5,0.2,0.1,0.05 3 2> "$out/small.log"
"$eval_bin" "$out/srp.json" "$out/srp.out.json" 0.5,0.1 1 2> "$out/srp.log"
"$eval_bin" "$out/big.json" "$out/big.out.json" 0.5 1 2> "$out/big.log"
date; uptime
snake -c 'import json,sys; print(json.dumps([r for f in sys.argv[2:] for r in json.load(open(f))], indent=1))' x \
  "$out/small.out.json" "$out/srp.out.json" "$out/big.out.json" > "$here/measure.json"
