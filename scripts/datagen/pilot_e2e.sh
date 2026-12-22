#!/usr/bin/env bash
# Pilot step 2 (RECORD_V1_SPEC.md): 1,000 spots of a mix end to end, all local (dry run: nothing uploaded).
#   bash scripts/datagen/pilot_e2e.sh MIX OUT_DIR [SPOTS]
# 1. the worker makes SPOTS records (block 0, slot 0 of 1, --allow-proposed) into OUT/hub as shards;
# 2. theta datagen validate over every shard;
# 3. resolve-check on 5 % of them on the other device (the CPU when there is no GPU);
# 4. Parquet compaction and its round trip;
# 5. a small net (numpy) trained on the Parquet, its held-out error printed.
# Builds go through the gate when GATE is set (GATE=path/to/gate.sh). Ready, not run: the owner starts the pilot.
set -euo pipefail
MIX=${1:?mix}; OUT=${2:?out dir}; SPOTS=${3:-1000}
HERE=$(cd "$(dirname "$0")/../.." && pwd)
cd "$HERE"
run() { if [ -n "${GATE:-}" ]; then bash "$GATE" "$@"; else "$@"; fi; }
run cargo build --release -p theta-cli
BIN=${CARGO_TARGET_DIR:-target}/release/theta
mkdir -p "$OUT"
SHA=$(git rev-parse HEAD)
"$BIN" datagen worker --mix "$MIX" --block 0 --slot 0 --of 1 --work "$OUT/work" --dry-run "$OUT/hub" \
  --machine pilot --device cpu --git-sha "$SHA" --allow-proposed --max-spots "$SPOTS" --shard-mb 50
SHARDS=()
while IFS= read -r f; do SHARDS+=("$f"); done < <(find "$OUT/hub/data" -name '*.jsonl.zst' | sort)
"$BIN" datagen validate "${SHARDS[@]}" | tee "$OUT/validate.txt"
"$BIN" datagen resolve-check --dry-run "$OUT/hub" --out "$OUT/resolve.json" --percent 5 --max-shards 1000 --device other --git-sha "$SHA" | tee "$OUT/resolve.txt"
snake scripts/datagen/compact_parquet.sn "$OUT/pilot.parquet" "${SHARDS[@]}" --all
snake scripts/datagen/compact_parquet.sn --check "$OUT/pilot.parquet" "${SHARDS[@]}" --all
snake scripts/datagen/pilot_net.sn "$OUT/pilot.parquet" | tee "$OUT/net.txt"
