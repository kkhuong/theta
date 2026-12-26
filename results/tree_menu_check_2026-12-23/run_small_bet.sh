#!/bin/bash
# The 1.1bb c-bet on monotone flops. SRP BTN vs BB (BB may not lead with a size, so only BTN's size varies): the free
# choice 1.1bb / b33 / b75, then each size alone. Then K72 rainbow for contrast, then 1.1bb in the 60bb 3-bet pots.
# $1 = pid of a paused solve to resume at the end.
cd "$(dirname "$0")/../.."
[ -n "$1" ] && trap "kill -CONT $1 2>/dev/null" EXIT
B=target/release/examples/tree_menu
R=results/tree_menu_check_2026-12-23/raw/small_bet
L=$R/../../run_small_bet.log
mkdir -p $R
go() { # SPOT TREE ACC [extra]
  local s=$1 t=$2 a=$3; shift 3
  grep -qsF "\"tree\":\"$t\"" $R/flop_${s/@/_}.jsonl && return
  echo "$(date +%T) $s $t" >> $L
  $B flop $s $R --trees $t --accuracy $a --max-iters 1200 --every 20 "$@" 2>>$L || echo "FAILED $s $t" >>$L
}
for b in Kh7h2h Qh8h5h; do for t in x:1.1bb+33+75/75/75 x:1.1bb/75/75 x:33/75/75 x:75/75/75; do go srp40@$b $t 0.05 --ip-bets-only; done; done
for b in Kh7h2h Qh8h5h Ah9h4h 7h6h5h QhJh9h; do go tbp60@$b x:1.1bb+15+33+75/75/75 0.05; done
for b in Ah8h3h 7h6h5h; do for t in x:1.1bb+33+75/75/75 x:1.1bb/75/75 x:33/75/75; do go srp40@$b $t 0.05 --ip-bets-only; done; done
go srp100@Kh7h2h x:1.1bb+33+75/75/75 0.1 --ip-bets-only
go srp40@Kh7d2c x:1.1bb+33+75/75/75 0.1 --ip-bets-only
echo "$(date +%T) done" >> $L
