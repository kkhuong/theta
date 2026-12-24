#!/bin/bash
# Timing subset on a quiet machine (run under scripts/bench.sh lock --quiet): four chip-EV turns, every re-solve case,
# cold and head starts back to back in one process; the load before and after each spot in timed/load.txt.
cd "$(dirname "$0")"
BIN=${RESOLVE_BIN:-${CARGO_TARGET_DIR:-../../target}/release/examples/resolve_bench}
for s in chip:Ks7d2c4h chip:Qs8s3s2d chip:Ah9d4cJs chip:Jd5s5h3c; do
  echo "$(date +%T) $s before $(sysctl -n vm.loadavg)" >> timed/load.txt
  "$BIN" "$s" --threads ${THREADS:-10} --lock cold,theta10,gtopen20 > "timed/${s/:/_}.jsonl"
  echo "$(date +%T) $s after $(sysctl -n vm.loadavg)" >> timed/load.txt
done
