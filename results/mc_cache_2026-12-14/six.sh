#!/bin/bash
# 6-max 20bb (Octopi's tree script and postflop rules, SB 0.5 / BB 1, ante 0.125 bb from every player, ChipEV) with the
# stand-in abstraction "classes" (96 MB tree) on 4 threads: light enough to run beside the other agents.
cd "$(dirname "$0")"
export ABSTRACTION=classes THREADS=4
bin=${THETA_BIN:-../../target-mc/release/theta}
one() { # deals runouts seed
  out=runs/six_$1_r$2_s$3.json
  [ -s "$out" ] && return
  snake mkargs.py six $1 $3 $2 runs/six_args.json
  /usr/bin/time -p env THETA_CACHE=off $bin call --json nash @runs/six_args.json > $out.tmp 2> runs/six_time.txt && mv $out.tmp $out
  echo -e "six\t$1\t$2\t$3\t$(awk '/real/{print $2}' runs/six_time.txt)\t$(awk '/user/{print $2}' runs/six_time.txt)\tload$(sysctl -n vm.loadavg | awk '{print $2}')" >> times.tsv
}
for d in 3e6 1e7; do for r in 1 8; do for s in 1 2 3; do one $d $r $s; done; done; done
one 4e7 8 100
one 4e7 1 100
