#!/bin/bash
# Runs the compact accuracy sweep on a fresh theta-website http server with a no-swap watchdog: the server is killed if
# swap grows by more than 1 GB over the start while the server holds 512 MB or more, or free + inactive memory falls
# under 10 % of the RAM.
#   run_sweep.sh BIN OUT_DIR [sweep.sn options]
BIN=$1; OUT=$2; shift 2
D=$(cd "$(dirname "$0")" && pwd)
mkdir -p $OUT/raw
ROOT=$(mktemp -d)
THETA_CACHE=off $BIN http --addr 127.0.0.1:0 --root $ROOT > $OUT/server.log 2>&1 &
SRV=$!
for i in $(seq 60); do PORT=$(grep -oE '127\.0\.0\.1:[0-9]+' $OUT/server.log | head -1 | cut -d: -f2); [ -n "$PORT" ] && break; sleep 1; done
echo "server pid $SRV port $PORT" | tee -a $OUT/run.log
swap0=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}')
ram=$(sysctl -n hw.memsize)
( while kill -0 $SRV 2>/dev/null; do
    rss=$(ps -o rss= -p $SRV | tr -d ' ')
    sw=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}')
    pg=$(vm_stat | awk '/page size of/ {print $8}')
    fi=$(vm_stat | awk '/Pages free|Pages inactive|Pages speculative/ {gsub("\\.","",$NF); s+=$NF} END {print s}')
    freepct=$(echo "$fi * $pg * 100 / $ram" | bc)
    echo "$(date +%H:%M:%S) rss_MB $((${rss:-0}/1024)) swap_MB $sw free_inactive_pct $freepct" >> $OUT/mem.log
    # Swap grew by 1 GB while this server holds at least 512 MB (it can be the cause: other agents' work moves swap
    # too, by up to 1.3 GB in a minute tonight), or free + inactive under 10 % of the RAM.
    if { [ "$(echo "$sw - $swap0 > 1024" | bc)" = 1 ] && [ "${rss:-0}" -gt 524288 ]; } || [ "$freepct" -lt 10 ]; then
      echo "WATCHDOG: swap $swap0 -> $sw MB, free+inactive $freepct %: killing the server" | tee -a $OUT/run.log $OUT/mem.log; kill $SRV
    fi
    sleep 5
  done ) &
WD=$!
snake $D/sweep.sn http://127.0.0.1:$PORT $OUT/raw "$@" 2>&1 | tee -a $OUT/run.log
kill $SRV 2>/dev/null; wait $SRV 2>/dev/null; kill $WD 2>/dev/null
rm -rf $ROOT
echo "done $(date)" | tee -a $OUT/run.log
