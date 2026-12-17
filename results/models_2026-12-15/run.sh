#!/bin/sh
# Player models measurements (stream W27, 2026-12-15). Usage: results/models_2026-12-15/run.sh [path/to/theta]
# Writes JSON results next to this script. Chip EV; antes as stated per run.
set -e
cd "$(dirname "$0")"
T=${1:-../../target-models/release/theta}
export THETA_CACHE=off
HU='"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first", "equity": {"model": "chip_ev"}, "iterations": 400, "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}'
for m in nit station maniac reg; do
  /usr/bin/time -p "$T" --json call preflop_trust "{\"hand\": {$HU, \"models\": {\"seats\": {\"SB\": \"$m\"}, \"hero\": \"BB\"}}, \"sweep\": true}" > e1_hu20_sb_$m.json 2> e1_hu20_sb_$m.time
done
SIX='"stacks": [12, 12, 12, 12, 12, 12], "big_blind": 1, "small_blind": 0.5, "ante": 0.125, "equity": {"model": "chip_ev"}, "iterations": 300'
"$T" --json call nash "{$SIX}" > e2_6max12_plain.json
/usr/bin/time -p "$T" --json call nash "{$SIX, \"models\": {\"seats\": {\"BU\": \"maniac\"}}}" > e2_6max12_bu_maniac.json 2> e2_6max12_bu_maniac.time
/usr/bin/time -p "$T" --json call nash "{$SIX, \"models\": {\"seats\": {\"BU\": \"maniac\"}, \"hero\": \"BB\", \"trust\": 0.5}}" > e2_6max12_bu_maniac_t50.json 2> e2_6max12_bu_maniac_t50.time
"$T" --json call model_from_vault '{"min_n": 20}' > e5_vault_population.json
"$T" --json call model_from_vault '{"min_n": 20, "format": "mtt", "tour_type": "SAT"}' > e5_vault_population_sat.json
# Postflop (needs one process for the spot's handle): theta-website on a free local port.
S=${2:-../../target-models/release/theta-website}
PORT=8797
"$S" http --addr 127.0.0.1:$PORT --root "$(mktemp -d)" > /dev/null 2>&1 &
SP=$!
trap 'kill $SP 2>/dev/null' EXIT
sleep 2
api() { curl -s -X POST "http://127.0.0.1:$PORT/api/$1" -H 'Content-Type: application/json' -d "$2"; }
RIVER='"board": "Ks9d5c2h2d", "pot": 20, "stack": 40, "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9,98", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s", "bets": {"river": {"bet": "50,100", "raise": "100"}}, "cap": 2, "accuracy": 0.2, "max_iterations": 600'
for m in station nit maniac; do
  api postflop_solve "{\"handle\": \"r_$m\", $RIVER}" > e4_river_${m}_solve.json
  api postflop_play_as_model "{\"handle\": \"r_$m\", \"model\": \"$m\", \"player\": \"ip\", \"aggressor\": \"ip\", \"max_iterations\": 600, \"accuracy\": 0.2}" > e4_river_${m}_model.json
  api postflop_node "{\"handle\": \"r_$m\", \"line\": \"c\"}" > e4_river_${m}_ip_after_check.json
  api postflop_node "{\"handle\": \"r_$m\", \"line\": \"b20\"}" > e4_river_${m}_ip_vs_pot_bet.json
  api postflop_trust "{\"handle\": \"r_$m\", \"sweep\": true, \"max_iterations\": 600, \"accuracy\": 0.2}" > e4_river_${m}_trust_sweep.json
  api postflop_close "{\"handle\": \"r_$m\"}" > /dev/null
done
