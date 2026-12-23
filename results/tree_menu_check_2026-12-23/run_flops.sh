#!/bin/bash
# Follow-up run: many flops, the same ranks rainbow / two-tone / monotone. Release build, one 4-thread solve at a time.
# Resumable: a (spot, tree) already in raw/ is skipped. Usage: run_flops.sh STAGE [SRP SPOTS] (grid60 | srp | grid100)
cd "$(dirname "$0")/../.."
B=target/release/examples/tree_menu
R=results/tree_menu_check_2026-12-23/raw
L=$R/../run_flops.log
one() { # SPOT TREE ACCURACY MAX [extra]
  local s=$1 t=$2 a=$3 m=$4; shift 4
  grep -qs "\"tree\":\"$t\"" "$R/flop_${s/@/_}.jsonl" && return
  echo "$(date +%T) $s $t" >> $L
  $B flop $s $R --trees $t --accuracy $a --max-iters $m --every 20 "$@" 2>>$L || echo "FAILED $s $t" >> $L
}
spot() { local s=$1; shift; for t in A C B; do one $s $t 0.05 1000; done; one $s RICH 0.1 1200 "$@"; }
case $1 in
grid60)
  # interleaved, so a cut-off run still spans the textures
  for b in Kh7h2h QhJh9c 7h6d5c KhKd4c Ah9h4h Kh7h2c 7h6h5h 9h9d3h Ah9d4c QhJh9h 7h6h5c KhKd4h Ah9h4c 9h9d3c QhJd9c; do spot tbp60@$b; done ;;
srp) # SRP: small trees at 0.1 % (cost), RICH f32 where it fits
  for s in ${2:-srp25@Kh7h2h srp40@Qh8h5h srp25@7h6h5h srp40@Ah8h3h}; do
    for t in A C B; do one $s $t 0.1 800; done; one $s RICH 0.1 1000
  done ;;
grid100)
  for b in Kh7h2h QhJh9c 7h6h5h KhKd4h 7h6h5c; do spot tbp100@$b; done ;;
esac
echo "$(date +%T) stage $1 done" >> $L
