#!/bin/sh
# One timing window: wait until no other agent builds or tests (nothing paused meanwhile), then
# pause W23's leaf-net data generation (results/leafnet_2026-12-14/PAUSE) and this stream's own
# long jobs, wait (at most 5 min) for an idle machine, run the E2/E3 timings, resume everything.
# Retries for up to 12 hours.
D=/Users/kkhuong/Code/theta/results/experiments_2026-12-14
P=/Users/kkhuong/Code/theta/results/leafnet_2026-12-14/PAUSE
quiet() { ! pgrep -x cargo >/dev/null && ! pgrep -x rustc >/dev/null && ! pgrep -f "release/deps/" >/dev/null; }
mine=""
resume() { rm -f $P; [ -n "$mine" ] && kill -CONT $mine 2>/dev/null; mine=""; }
trap resume EXIT
start=$(date +%s)
while [ $(( $(date +%s) - start )) -lt 43200 ]; do
  # Phase 1: two quiet checks 2 minutes apart, nothing paused.
  if ! quiet; then sleep 30; continue; fi
  sleep 120
  quiet || continue
  touch $P
  mine=$(pgrep -f "examples/continuation_ft|examples/continuation_icmout|examples/plateau_preflop" | tr '\n' ' ')
  [ -n "$mine" ] && kill -STOP $mine
  ok=0
  for i in $(seq 1 30); do
    busy=0
    for pid in $(pgrep -f leafnet_data); do
      c=$(ps -o %cpu= -p $pid | awk '{print int($1)}'); [ "${c:-0}" -gt 5 ] && busy=1
    done
    quiet || busy=2
    [ $busy = 2 ] && break
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    if [ $busy = 0 ] && awk "BEGIN{exit !($load < 3)}"; then ok=1; break; fi
    sleep 10
  done
  if [ $ok = 0 ]; then echo "$(date) not idle (load $(sysctl -n vm.loadavg)); resuming, retry later"; resume; sleep 300; continue; fi
  echo "idle: $(date), load $(sysctl -n vm.loadavg), swap $(sysctl -n vm.swapusage)"
  $D/scripts/timing.sh $D/timing turn_srp 5 "dcfr dcfr-pf sapcfr+ apcfr+ sapdcfr+ apdcfr+ iro-prm+ dcfr/li dcfr+/li"
  $D/scripts/timing.sh $D/timing icm_turn 5 "dcfr sapcfr+ sapdcfr+ dcfr+/li"
  $D/scripts/timing.sh $D/timing flop_small 10 "dcfr sapdcfr+ dcfr/li dcfr+/li"
  $D/scripts/timing.sh $D/timing flop_k72 10 "dcfr dcfr+/li"
  echo "done: $(date), load $(sysctl -n vm.loadavg), swap $(sysctl -n vm.swapusage), others: $(pgrep -x cargo | wc -l) cargo"
  exit 0
done
echo "no idle window in 12 hours"
