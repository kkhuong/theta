#!/bin/bash
# usage: run.sh SPOT DEALS RUNOUTS SEED... ; outputs runs/SPOT_DEALS_rRUNOUTS_sSEED.json and appends wall/user time to times.tsv
cd "$(dirname "$0")"
spot=$1 deals=$2 r=$3; shift 3
mkdir -p runs
for s in "$@"; do
  # Wait until swap is under 3 GB or the machine is quiet (coordinator, 2026-12-14: five agents share the machine).
  while true; do
    used=$(sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9.]+)M.*/\1/')
    free=$(memory_pressure | awk '/free percentage/{gsub("%","",$NF); print $NF}')
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    # Swap under 3 GB, or (swap used is sticky on macOS) a quiet machine with most memory free.
    awk "BEGIN{exit !($used < 3072 || ($load < 6 && $free >= 60 && $used < 3600))}" && break
    echo "swap $used MB, free $free%, waiting" >&2; sleep 30
  done
  out=runs/${spot}_${deals}_r${r}_s${s}.json
  [ -s "$out" ] && continue
  snake mkargs.py $spot $deals $s $r runs/args.json
  load=$(sysctl -n vm.loadavg | awk '{print $2}')
  /usr/bin/time -p env THETA_CACHE=off ${THETA_BIN:-../../target-mc/release/theta} call --json nash @runs/args.json > $out.tmp 2> runs/time.txt && mv $out.tmp $out
  echo -e "$spot\t$deals\t$r\t$s\t$(awk '/real/{print $2}' runs/time.txt)\t$(awk '/user/{print $2}' runs/time.txt)\tload$load" >> times.tsv
done
