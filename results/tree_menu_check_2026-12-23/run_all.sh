#!/bin/bash
# Serial driver used for the 2026-12-23 run (4 cores, 15 GB): spots in priority order, so a cut-off run still spans the depths.
cd "$(dirname "$0")/../.."
B=target/fast-test/examples/tree_menu
R=results/tree_menu_check_2026-12-23/raw
L=/tmp/tree_menu_run.log
run() { echo "$(date +%T) $*" >> $L; $B "$@" 2>>$L; }
# 1. where RICH's difference from A comes from (tbp60_k72r), 0.1 % of the pot
run flop tbp60_k72r $R --trees "x:25+33+50+75+125/75/75" --accuracy 0.1 --max-iters 1200
run flop tbp60_k72r $R --trees "x:33/75/33+75+125" --accuracy 0.1 --max-iters 1200
run flop tbp60_k72r $R --trees "x:33/33+75+125/33+75+125" --accuracy 0.1 --max-iters 1200
# 2. turn / river subgames of that spot
run sub tbp60_k72r $R --accuracy 0.1 --max-iters 800
# 3. small menus on the other spots, depth by depth
for s in tbp100_a94r srp25_k72r srp40_k72r tbp60_qjtt srp100_k72r srp25_qjtt tbp100_t84r_co srp40_t98tt; do
  run flop $s $R --trees A,C,B --accuracy 0.05 --max-iters 700
done
# 4. second rich reference
run flop tbp100_a94r $R --trees RICH --accuracy 0.1 --max-iters 1200
for s in tbp100_a94r srp25_k72r tbp60_qjtt tbp100_t84r_co; do run sub $s $R --accuracy 0.1 --max-iters 800; done
echo "$(date +%T) done" >> $L
