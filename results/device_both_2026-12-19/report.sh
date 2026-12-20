#!/usr/bin/env bash
# Batch-level both: one postflop_report solved with the CPU worker alone vs with a GPU worker beside it.
#   results/device_both_2026-12-19/report.sh THETA_BIN OUT_DIR [reps]
# Run in the night window under `scripts/bench.sh lock --quiet -- ...` (a quiet machine). Each run is a fresh process
# (THETA_CACHE=off, THETA_TUNE=off: no tuning file, devices explicit). The order alternates each repeat.
# The spot: a single-raised pot, BB defends vs BTN open (theta tune's ranges), pot 1000, 4000 behind (40 bb at
# 100 a bb: pot 10 bb = 2.5 bb open called plus the blinds' dead money rounded; no ante, the pot is dead money at the
# root), the shared standard report sizes (flop b33 b75, turn and river b75, no raises, cap 2), report accuracy 1.5 %
# of the pot, the settled-root check on (the report's defaults), 6 flops of different textures.
set -euo pipefail
BIN=${1:?theta binary}; OUT=${2:?out dir}; REPS=${3:-3}
mkdir -p "$OUT"
BB_DEFEND="99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o"
BTN_OPEN="22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"
FLOPS='["Kh7d2c","9s8s4d","AhJc5d","Qc6c3s","Td9h2s","7c7d3h"]'
args() {
  printf '{"spot":{"pot":1000,"stack":4000,"oop_range":"%s","ip_range":"%s"},"standard_sizes":true,"flops":%s,"refresh":true,"device":"%s"}' \
    "$BB_DEFEND" "$BTN_OPEN" "$FLOPS" "$1"
}
export THETA_CACHE=off THETA_TUNE=off
for r in $(seq 1 "$REPS"); do
  if [ $((r % 2)) = 1 ]; then order="cpu both"; else order="both cpu"; fi
  for d in $order; do
    args "$d" > "$OUT/args_$d.json"
    /usr/bin/time -l "$BIN" --json call postflop_report "@$OUT/args_$d.json" > "$OUT/$d.$r.json" 2> "$OUT/$d.$r.time"
    snake -c "import json,sys; j=json.load(open(sys.argv[1])); print(sys.argv[2], sys.argv[3], j['seconds'], j['run_device']['used'], j['run_device']['flops_by_device'], [ (f['flop'], f['device'], f['seconds'], f['iterations']) for f in j['flops']])" "$OUT/$d.$r.json" "$d" "$r" | tee -a "$OUT/runs.txt"
  done
done
