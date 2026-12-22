#!/bin/sh
# Raise corrections in player models (stream W32, 2026-12-15). Usage: results/models_raise_2026-12-15/run.sh [path/to/theta]
# VAULT is opened read-only. Chip EV; antes as stated per run (see README.md).
set -e
cd "$(dirname "$0")"
T=${1:-../../target-w32/release/theta}
export THETA_CACHE=off
# 1. VAULT population and SAT models with corrections (every opponent, min_n 20).
"$T" --json call model_from_vault '{"min_n": 20}' > vault_population.json
"$T" --json call model_from_vault '{"min_n": 20, "format": "mtt", "tour_type": "SAT"}' > vault_population_sat.json
# 2. The hero's own model (cards always known: hand rows).
HERO=$(sqlite3 -readonly "file:$HOME/Library/Application Support/Hand Vault/hand-vault.db?mode=ro&immutable=1" \
  "SELECT json_extract(p.value,'$.name') FROM hands, json_each(json_extract(data,'$.hand.players')) p WHERE json_extract(p.value,'$.isHero') GROUP BY 1 ORDER BY count(*) DESC LIMIT 1")
"$T" --json call model_from_vault "{\"min_n\": 20, \"player\": \"$HERO\"}" | sed "s/$HERO/<hero>/g" > vault_hero.json   # the screen name stays out of the repository
# 3. The population model on the BB, heads-up 20bb and 12bb (BB ante 1bb posted by the big blind before the blind,
#    from the stack), SB opens 2.5bb / 2bb or jams; with and without the corrections.
snake apply.py "$T"
