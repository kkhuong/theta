#!/bin/bash
# Flop confirmation (narrow ranges: exp_bench's BB defend / BTN open on the 40bb chip-EV pot and stacks), every re-solve
# case, Theta's and GTOpen's lock restarts; one JSON line per solve in flops/SPOT.jsonl.
cd "$(dirname "$0")"
BIN=${RESOLVE_BIN:-${CARGO_TARGET_DIR:-../../target}/release/examples/resolve_bench}
for s in "${@:-chip:Ks7d2c chip:Th9h6c}"; do
  for x in $s; do
    [ -s "flops/${x/:/_}.jsonl" ] && continue
    echo "$(date +%T) $x $(sysctl -n vm.loadavg)" >&2
    THETA_RESOLVE_RANGES=narrow "$BIN" "$x" --threads ${THREADS:-4} --lock cold,theta10,gtopen20 > "flops/${x/:/_}.jsonl.part" && mv "flops/${x/:/_}.jsonl.part" "flops/${x/:/_}.jsonl"
  done
done
