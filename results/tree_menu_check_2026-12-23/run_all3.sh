#!/bin/bash
# Third driver: run_all2.sh was stopped after the srp40_k72r B solve began (time); this does the cheap 3-bet-pot spots instead of srp100_k72r.
cd "$(dirname "$0")/../.."
B=target/fast-test/examples/tree_menu
R=results/tree_menu_check_2026-12-23/raw
L=/tmp/tree_menu_run.log
run() { echo "$(date +%T) $*" >> $L; $B "$@" 2>>$L; }
while pgrep -x tree_menu >/dev/null; do sleep 5; done
for s in tbp100_k72r tbp100_t84r_co tbp60_qjtt; do run flop $s $R --trees A,C,B --accuracy 0.05 --max-iters 700; done
echo "$(date +%T) done" >> $L
