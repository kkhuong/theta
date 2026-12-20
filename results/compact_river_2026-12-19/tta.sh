#!/bin/bash
# Time to accuracy of the compact levers (results/compact_river_2026-12-19, "Levers on demand"): the turn to 1.0 % and
# flop_small to 1.5 % (postflop_report's accuracy), max 3000 iterations, the solve's own exploitability checks (default
# cadence, spike guard on as for every compact solve), each configuration REPS times in a rotating order through
# ab_levers.sh (mem.sh: the no-swap watchdog). Run under the benchmark lock:
#   scripts/bench.sh lock --quiet -- results/compact_river_2026-12-19/tta.sh OUT_DIR REPS CONFIG [CONFIG ...]
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$1; REPS=$2; shift 2
CASES="turn:compact:3000" EXTRA='{"accuracy": 1.0}' "$HERE/ab_levers.sh" "$OUT/turn" "$REPS" "$@"
CASES="flop_small:compact:3000" EXTRA='{"accuracy": 1.5}' "$HERE/ab_levers.sh" "$OUT/flop_small" "$REPS" "$@"
