#!/bin/bash
# Any mode (mac_mode.sh day|night|max). Replaces mac_switch.sh (the owner 2026-12-20 19:40: "get max value out of my hardware"): the night run started at 19:40
# instead of 22:00. At 21:55 the night workers pause (mac_data/PAUSE) for the CubeCL cache timing; once it is done (or
# 23:00, or the 01:00 cap) PAUSE is removed and they carry on until 08:00; then mac_train.sh trains and checks v3.
set -u
D=results/leafnet_fgs_2026-12-20; O=$D/mac_data
C=$HOME/code-wt-theta-cubecl3/theta/results/gpu_cubecl_2026-12-20/raw/mac_cache.jsonl
L=$HOME/Code/.bench_lock
at() { date -j -f "%H:%M" "$1" +%s; }
log() { echo "$(date '+%H:%M:%S') $*"; }
while [ "$(date +%s)" -lt "$(at 21:55)" ]; do sleep 30; done
touch $O/PAUSE; log "PAUSE set"
t0=$(date +%s); late=$(at 23:00); cap=$(( $(at 01:00) + 86400 ))
while :; do
  now=$(date +%s); done_c=0
  [ -f "$C" ] && [ "$(stat -f %m "$C")" -gt "$t0" ] && done_c=1
  if [ ! -d "$L" ] && { [ $done_c = 1 ] || [ "$now" -ge "$late" ]; }; then break; fi
  [ "$now" -ge "$cap" ] && { log "01:00 cap"; break; }
  sleep 60
done
rm -f $O/PAUSE; log "cubecl done=$done_c; PAUSE removed"
while [ "$(date +%s)" -lt "$(( $(at 08:00) + ($(date +%H) >= 12 ? 86400 : 0) ))" ] || pgrep -f "leafnet_data $O/data_" >/dev/null; do sleep 60; done
log "night run ended"
bash $D/mac_train.sh
log "morning training done (train_v3/run.txt)"
