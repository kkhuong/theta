#!/usr/bin/env bash
# Long solve of one flop with every check's first-decision frequencies recorded (settle on with a band that never
# holds the solve back), for calibrating the settled-root check.
# Usage: trace.sh THETA_BIN OUT_DIR FLOP ACCURACY MAX_IT THREADS [TAG] [KEY=JSON ...]
set -euo pipefail
bin=$1 out=$2 flop=$3 acc=$4 max=$5 threads=$6 tag=${7:-}
shift 7 2>/dev/null || shift $#
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
req="$out/$flop$tag.req.json"
snake "$here/spot.sn" "$req" "$acc" "$max" "board=$flop" "threads=$threads" 'settle={"band_pp": 100, "checks": 2, "min_iterations": 0}' "$@" >/dev/null
start=$(date +%s)
THETA_CACHE=off "$bin" call postflop_solve @"$req" --json > "$out/$flop$tag.json" 2> "$out/$flop$tag.log"
echo "$flop$tag $(( $(date +%s) - start )) s"
