#!/bin/bash
# Runs resolve_bench on every spot, one JSON line per solve into data/SPOT.jsonl (skips spots already done).
# Usage: bash run.sh [SPOT ...]   (build first: cargo build --release -p theta-postflop --example resolve_bench)
# Run under the machine gate: bash gate.sh bash run.sh
cd "$(dirname "$0")"
BIN=${RESOLVE_BIN:-${CARGO_TARGET_DIR:-../../target}/release/examples/resolve_bench}
THREADS=${THREADS:-4}
SPOTS=("$@")
[ ${#SPOTS[@]} -eq 0 ] && SPOTS=(chip:Ks7d2c4h chip:Qs8s3s2d chip:Th9h6c2d chip:Ah9d4cJs chip:8c7c2dKh chip:Jd5s5h3c chip:AsKd3h7c chip:6h5h4cQd icm:Kh7d2c5s icm:Qs8s3s2d icm:Th9h6c2d icm:Ah9d4cJs)
mkdir -p data
for s in "${SPOTS[@]}"; do
  out="data/${s/:/_}.jsonl"
  [ -s "$out" ] && grep -q '"case":"size","how":"carry20"' "$out" && continue
  echo "$(date +%T) $s" >&2
  "$BIN" "$s" --threads "$THREADS" ${RESOLVE_ARGS:-} > "$out.part" && mv "$out.part" "$out"
done
