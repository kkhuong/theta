#!/bin/bash
# One postflop_solve process under /usr/bin/time -l and a no-swap watchdog: prints one TSV line
#   label spot storage iterations estimate_bytes nodes peak_rss_bytes peak_footprint_bytes wall_s solve_s exploitability_pct
#   mem.sh THETA_BIN LABEL SPOT STORAGE ITERATIONS [EXTRA_JSON]
# The watchdog (every 2 s) kills the process when swap grows by 512 MB or free + inactive + speculative memory falls
# under 10 % of the RAM. Settings: THETA_CACHE=off, THETA_TUNE=off, every core; request from req.sn (accuracy 0.01 %,
# so ITERATIONS iterations run; memory_mb 12000). OUTDIR=DIR keeps each answer as DIR/LABEL_SPOT_STORAGE_ITERATIONS.json.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=$1; LABEL=$2; SPOT=$3; ST=$4; IT=$5; EXTRA=${6:-'{}'}
TMP=$(mktemp -d)
snake "$HERE/req.sn" "$SPOT" "$ST" "$IT" "$TMP/req.json" "$EXTRA"
swap0=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}'); ram=$(sysctl -n hw.memsize)
THETA_CACHE=off THETA_TUNE=off /usr/bin/time -l "$BIN" --json call postflop_solve @"$TMP/req.json" > "$TMP/out.json" 2> "$TMP/time.txt" &
PID=$!
( while kill -0 $PID 2>/dev/null; do
    sw=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}')
    fi=$(vm_stat | awk '/Pages free|Pages inactive|Pages speculative/ {gsub("\\.","",$NF); s+=$NF} END {print s}')
    pct=$(echo "$fi * 16384 * 100 / $ram" | bc)
    if [ "$(echo "$sw - $swap0 > 512" | bc)" = 1 ] || [ "$pct" -lt 10 ]; then
      echo "WATCHDOG: swap $swap0 -> $sw MB, free+inactive $pct %: killing" >&2; pkill -P $PID; kill $PID; fi
    sleep 2
  done ) &
WD=$!
wait $PID 2>/dev/null
kill $WD 2>/dev/null; wait $WD 2>/dev/null
rss=$(awk '/maximum resident set size/ {print $1}' "$TMP/time.txt")
fp=$(awk '/peak memory footprint/ {print $1}' "$TMP/time.txt")
wall=$(awk '/ real / {print $1}' "$TMP/time.txt")
snake - "$TMP/out.json" "$LABEL" "$SPOT" "$ST" "$IT" "$rss" "$fp" "$wall" <<'PY'
import json, sys
path, label, spot, st, it, rss, fp, wall = sys.argv[1:]
try:
    r = json.load(open(path))
    r = r.get('result', r)
    e = r['run']['estimate']
    print('\t'.join(map(str, [label, spot, st, r['iterations'], e['memory_bytes'], e['nodes'], rss, fp, wall, round(r['run'].get('elapsed_ms', 0.0) / 1000, 3), round(r['exploitability_pct'], 4)])))
except Exception as x:
    print('\t'.join([label, spot, st, it, 'ERROR', str(x)[:200], rss, fp, wall]))
    print(open(path).read()[:500], file=sys.stderr)
PY
[ -n "${OUTDIR:-}" ] && mkdir -p "$OUTDIR" && cp "$TMP/out.json" "$OUTDIR/${LABEL}_${SPOT}_${ST}_${IT}.json"
rm -rf "$TMP"
