#!/bin/bash
# One postflop_solve process under /usr/bin/time -l and a no-swap watchdog (as results/compact_river_2026-12-19/mem.sh),
# printing one TSV line (columns in `cols.txt`):
#   run_one.sh THETA_BIN LABEL SPOT STORAGE [EXTRA_JSON]
# The watchdog (every 2 s) kills the process when swap grows by 512 MB or free + inactive + speculative memory falls
# under 8 % of the RAM. Settings: THETA_CACHE=off, THETA_TUNE=off, every core, device cpu; request from req.sn.
# OUTDIR=DIR keeps the answer (strategies stripped by slim) as DIR/LABEL_SPOT_STORAGE_REP.json.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=$1; LABEL=$2; SPOT=$3; ST=$4; EXTRA=${5:-'{}'}
TMP=$(mktemp -d)
SR=${THETA_STOCHASTIC_ROUNDING:-}; [ "$ST" = 16bit_sr ] && SR=strategy
snake "$HERE/req.sn" "$SPOT" "$ST" "$TMP/req.json" "$EXTRA"
swap0=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}'); ram=$(sysctl -n hw.memsize)
THETA_STOCHASTIC_ROUNDING=$SR THETA_CACHE=off THETA_TUNE=off THETA_DEVICE=cpu /usr/bin/time -l "$BIN" --json call postflop_solve @"$TMP/req.json" > "$TMP/out.json" 2> "$TMP/time.txt" &
PID=$!
( while kill -0 $PID 2>/dev/null; do
    sw=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}')
    fi=$(vm_stat | awk '/Pages free|Pages inactive|Pages speculative/ {gsub("\\.","",$NF); s+=$NF} END {print s}')
    pct=$(echo "$fi * 16384 * 100 / $ram" | bc)
    if [ "$(echo "$sw - $swap0 > 512" | bc)" = 1 ] || [ "$pct" -lt 8 ]; then
      echo "WATCHDOG: swap $swap0 -> $sw MB, free+inactive $pct %: killing" >&2; pkill -P $PID; kill $PID; fi
    sleep 2
  done ) &
WD=$!
wait $PID 2>/dev/null
kill $WD 2>/dev/null; wait $WD 2>/dev/null
rss=$(awk '/maximum resident set size/ {print $1}' "$TMP/time.txt")
wall=$(awk '/ real / {print $1}' "$TMP/time.txt")
snake "$HERE/parse.sn" "$TMP/out.json" "$LABEL" "$SPOT" "$ST" "$rss" "$wall" "${OUTDIR:-}" "${REP:-1}"
grep WATCHDOG "$TMP/time.txt" >&2
rm -rf "$TMP"
