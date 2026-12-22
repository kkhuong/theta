#!/bin/bash
# Tonight's hand-over (2026-12-20): the day run pauses at 21:55 (mac_data/PAUSE) so the CubeCL cache timing
# (results/gpu_cubecl_2026-12-20 in ~/code-wt-theta-cubecl3, bench lock, load < 3) can run; once it has finished, or if
# it has not started by 23:00, the paused day workers (idle in their PAUSE loop) are stopped and the night run starts
# until 08:00, then mac_train.sh trains and checks v3 (at 01:00 regardless, should something else hold the bench lock all night).   bash mac_switch.sh   (from theta/, in the background)
set -u
D=results/leafnet_fgs_2026-12-20; O=$D/mac_data
C=$HOME/code-wt-theta-cubecl3/theta/results/gpu_cubecl_2026-12-20/raw/mac_cache.jsonl
L=$HOME/Code/.bench_lock
at() { date -j -f "%H:%M" "$1" +%s; }
log() { echo "$(date '+%H:%M:%S') $*"; }
while [ "$(date +%s)" -lt "$(at 21:55)" ]; do sleep 30; done
touch $O/PAUSE; log "PAUSE set"
t0=$(date +%s); late=$(at 23:00); cap=$(( $(at 01:00) + 86400 ))  # fixed at 21:55, before midnight
while :; do
  now=$(date +%s)
  done_c=0; [ -f "$C" ] && [ "$(stat -f %m "$C")" -gt "$t0" ] && done_c=1
  if [ ! -d "$L" ] && { [ $done_c = 1 ] || [ "$now" -ge "$late" ]; }; then break; fi
  # Something else holding the lock all night must not cost the whole night: go at 01:00 regardless.
  [ "$now" -ge "$cap" ] && { log "01:00 cap"; break; }
  sleep 60
done
log "cubecl done=$done_c lock free; stopping the idle day workers"
for p in $(pgrep -f "leafnet_data $O/data_.*_day_w"); do
  # Only once its log says it is paused (no spot in progress).
  log_f=$(ps -o command= -p $p | awk '{print $2}' | sed 's/\.jsonl$/.log/')
  for _ in $(seq 1 60); do tail -1 "$log_f" | grep -q "paused" && break; sleep 30; done
  kill $p; log "stopped $p ($log_f)"
done
rm -f $O/PAUSE; log "PAUSE removed; night run"
bash $D/mac_data.sh night
log "night run ended"
bash $D/mac_train.sh
log "morning training done (train_v3/run.txt)"
