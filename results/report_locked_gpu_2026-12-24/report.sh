#!/usr/bin/env bash
# One postflop_report against a player model: the CPU worker alone (what every such report ran as before 2026-12-24),
# shared with a GPU worker (device both), and every flop on the GPU.
#   results/report_locked_gpu_2026-12-24/report.sh THETA_BIN OUT_DIR [reps] [flops: 6 | 1]
# Timings: a release binary in the night window under `scripts/bench.sh lock --quiet -- ...`. Each run is a fresh process
# (THETA_CACHE=off, THETA_TUNE=off: no tuning file, devices explicit); the order turns each repeat.
# The spot is results/device_both_2026-12-19's: BB defends vs BTN open (theta tune's ranges), pot 1000, 4000 behind, no
# ante (the pot is dead money at the root), standard report sizes (flop b33 b75, turn and river b75, no raises, cap 2),
# accuracy 1.5 % of the pot, the settled-root check on, 6 flops. Two models on IP (the BTN, the preflop raiser):
#   free   bets 60 % of the time when nobody has, no number for facing a bet: the answer is a second solve;
#   fixed  the built-in "station", a number for every decision: the answer is one walk on the CPU.
# MODELS="free fixed" and DEVICES="cpu both gpu" choose; SPOT_EXTRA adds spot settings (JSON members, e.g.
# '"settle":false,"max_iterations":8').
set -euo pipefail
BIN=${1:?theta binary}; OUT=${2:?out dir}; REPS=${3:-3}; N=${4:-6}
mkdir -p "$OUT"
PY=$(command -v snake || command -v python3)
BB_DEFEND="99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o"
BTN_OPEN="22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"
FLOPS='["Kh7d2c","9s8s4d","AhJc5d","Qc6c3s","Td9h2s","7c7d3h"]'
model() { [ "$1" = fixed ] && echo '"station"' || echo '{"name":"bettor","postflop":{"any":{"stab":0.6,"cbet":0.6,"lead":0.6}}}'; }
export THETA_CACHE=off THETA_TUNE=off
timer=(); if [ -x /usr/bin/time ]; then [ "$(uname)" = Darwin ] && timer=(/usr/bin/time -l) || timer=(/usr/bin/time -v); fi
for r in $(seq 1 "$REPS"); do
  order=${DEVICES:-"cpu both gpu"}
  [ $((r % 2)) = 1 ] || order=$(echo "$order" | tr ' ' '\n' | sed -n '1!G;h;$p' | tr '\n' ' ')
  for m in ${MODELS:-free fixed}; do for d in $order; do
    a="$OUT/args_${m}_$d.json"; o="$OUT/${m}_$d.$r"
    printf '{"spot":{"pot":1000,"stack":4000,"oop_range":"%s","ip_range":"%s"%s},"standard_sizes":true,"flops":%s,"limit":%s,"refresh":true,"device":"%s","villain_model":{"model":%s,"player":"ip","aggressor":"ip"}}' \
      "$BB_DEFEND" "$BTN_OPEN" "${SPOT_EXTRA:+,$SPOT_EXTRA}" "$FLOPS" "$N" "$d" "$(model "$m")" > "$a"
    "${timer[@]}" "$BIN" --json call postflop_report "@$a" > "$o.json" 2> "$o.time"
    "$PY" -c '
import json, sys
j = json.load(open(sys.argv[1])); rd = j["run_device"]
print(sys.argv[2], j["seconds"], rd["used"], rd["why"], rd["flops_by_device"], rd.get("memory"), rd.get("gpu_worker_stopped"),
      [(f["flop"], f["device"], f["seconds"], f["iterations"], f["oop"]["ev"], f["villain_model"]["solved_again"]) for f in j["flops"]])' "$o.json" "$m $d $r" | tee -a "$OUT/runs.txt"
  done; done
done
