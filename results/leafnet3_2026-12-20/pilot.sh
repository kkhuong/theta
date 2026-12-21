#!/bin/bash
# The three-player leaf net's pilot data (README.md, section 3): 3 workers, one solver thread each, nice 20.
# A second group of 3 (after the speed work lands, ~10:00) runs with GROUP=b: other spot numbers (offset 100000).
# Pause all: touch results/leafnet3_2026-12-20/data/PAUSE. Stop: pkill -f 'leafnet3_data .*pilot_'.
set -eu
cd "$(dirname "$0")/data"
BIN=${BIN:-$HOME/Code/.theta-target-leaf3/release/examples/leafnet3_data}
GROUP=${GROUP:-a}
OFFSET=0
[ "$GROUP" = b ] && OFFSET=100000
COUNT=${COUNT:-400}
for w in 0 1 2; do
  LEAF3_WORKER=$w LEAF3_WORKERS=3 LEAF3_OFFSET=$OFFSET nohup nice -n 20 "$BIN" "pilot_${GROUP}_w$w.jsonl" "$COUNT" \
    >> "pilot_${GROUP}_w$w.log" 2>&1 &
done
echo "started group $GROUP"
