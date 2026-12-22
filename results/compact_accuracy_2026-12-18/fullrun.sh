#!/bin/bash
# Item 4: one full run of the GTOW-exact Ks7d2c flop tree in compact storage (compare_gtow.js's request, no --light),
# on a theta-website http server, with the no-swap watchdog (swap +1 GB or free+inactive under 10 %: kill).
# Records peak RSS, wall time, iterations, exploitability, and BB's root / BTN's c-bet frequencies.
#   fullrun.sh BIN OUT_DIR
BIN=$1; OUT=$2
mkdir -p $OUT
echo "start $(date)" > $OUT/run.log
vm_stat > $OUT/vm_before.txt; sysctl vm.swapusage >> $OUT/vm_before.txt
ROOT=$(mktemp -d)
THETA_CACHE=off $BIN http --addr 127.0.0.1:0 --root $ROOT > $OUT/server.log 2>&1 &
SRV=$!
for i in $(seq 60); do PORT=$(grep -oE '127\.0\.0\.1:[0-9]+' $OUT/server.log | head -1 | cut -d: -f2); [ -n "$PORT" ] && break; sleep 1; done
swap0=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}'); ram=$(sysctl -n hw.memsize); peak=0
( while kill -0 $SRV 2>/dev/null; do
    rss=$(ps -o rss= -p $SRV | tr -d ' '); rss=${rss:-0}
    sw=$(sysctl -n vm.swapusage | awk '{gsub("M","",$6); print $6}')
    fi=$(vm_stat | awk '/Pages free|Pages inactive|Pages speculative/ {gsub("\\.","",$NF); s+=$NF} END {print s}')
    freepct=$(echo "$fi * 16384 * 100 / $ram" | bc)
    echo "$(date +%H:%M:%S) rss_MB $((rss/1024)) swap_MB $sw free_inactive_pct $freepct" >> $OUT/mem.log
    if [ "$(echo "$sw - $swap0 > 1024" | bc)" = 1 ] || [ "$freepct" -lt 10 ]; then
      echo "WATCHDOG: swap $swap0 -> $sw MB, free+inactive $freepct %: killing" | tee -a $OUT/run.log; kill $SRV
    fi
    sleep 5
  done ) &
snake "$(cd "$(dirname "$0")" && pwd)/fullrun.sn" http://127.0.0.1:$PORT $OUT 2>&1 | tee -a $OUT/run.log
kill $SRV 2>/dev/null; rm -rf $ROOT
echo "end $(date)" >> $OUT/run.log
