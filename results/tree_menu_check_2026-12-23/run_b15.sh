#!/bin/bash
# b15 on monotone flops (60bb 3-bet pots): RICH + b15, and the small menu C with b15 instead of / beside b33.
# Own build folder, so the running run_flops.sh keeps its binary. Runs beside it: solve times are noisy.
cd "$(dirname "$0")/../.."
B=target/b15/release/examples/tree_menu
R=results/tree_menu_check_2026-12-23/raw/b15
L=$R/../../run_b15.log
mkdir -p $R
for b in Kh7h2h Ah9h4h QhJh9h 7h6h5h; do
  for t in x:15/75/75 x:15+33/75/75 x:15+25+33+50+75+125/33+75+125/33+75+125; do
    grep -qsF "\"tree\":\"$t\"" $R/flop_tbp60_$b.jsonl && continue
    a=0.05; [[ $t == x:15+25* ]] && a=0.1
    $B flop tbp60@$b $R --trees $t --accuracy $a --max-iters 1200 --every 20 2>>$L || echo "FAILED $b $t" >>$L
  done
done
echo "done" >> $L
