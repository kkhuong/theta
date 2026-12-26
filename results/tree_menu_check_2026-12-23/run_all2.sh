#!/bin/bash
# Second serial driver (replaces the tail of run_all.sh after the first four steps; see README "How the run went").
cd "$(dirname "$0")/../.."
B=target/fast-test/examples/tree_menu
R=results/tree_menu_check_2026-12-23/raw
L=/tmp/tree_menu_run.log
run() { echo "$(date +%T) $*" >> $L; $B "$@" 2>>$L; }
while pgrep -x tree_menu >/dev/null; do sleep 5; done   # the srp25_k72r solve started by run_all.sh
for s in tbp60_k72r tbp100_a94r srp25_k72r tbp60_qjtt tbp100_t84r_co srp40_k72r srp100_k72r tbp100_k72r; do run sub $s $R --accuracy 0.1 --max-iters 800; done
run flop tbp100_a94r $R --trees RICH --accuracy 0.1 --max-iters 1200
run flop srp40_k72r $R --trees A,B --accuracy 0.1 --max-iters 700
run flop srp100_k72r $R --trees A,B --accuracy 0.1 --max-iters 700
for s in tbp60_qjtt tbp100_t84r_co tbp100_k72r tbp60_654tt tbp60_a94r; do run flop $s $R --trees A,C,B --accuracy 0.05 --max-iters 700; done
echo "$(date +%T) done" >> $L
