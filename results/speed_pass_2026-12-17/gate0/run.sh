#!/bin/bash
# Gate 0 of the GTOpen sampling idea (docs/research/gtopen_sampling_2026-12-17.md §4): mc6 (6-max 25bb, BB ante 1bb
# posted first from the stack, ChipEV, tree 2.2bb / 3x / all-in, 20M deals, every core) with runouts 1, 2 and 8,
# alternating, REPS repeats each, under `scripts/bench.sh lock --quiet`.
#   scripts/bench.sh lock --quiet -- results/speed_pass_2026-12-17/gate0/run.sh THETA_BIN [REPS]
BIN=$1; REPS=${2:-3}
OUT=$(cd "$(dirname "$0")" && pwd)
MC6='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","3x","all-in"]},"engine":"monte_carlo","iterations":20000000,"nodes":{"depth":1}'
echo -e "rep\truns\twall_s\tcpu_s\trss_mb" > $OUT/times.tsv
for rep in $(seq 1 $REPS); do
  for r in 8 2 1; do
    [ $((rep % 2)) = 0 ] && r=$((r == 8 ? 1 : (r == 1 ? 8 : 2)))
    THETA_CACHE=off THETA_TUNE=off /usr/bin/time -l $BIN --json call nash "${MC6},\"runouts\":$r}" > $OUT/out_r$r.json 2> $OUT/time.txt
    wall=$(awk '/ real /{print $1}' $OUT/time.txt); usr=$(awk '/ real /{print $3}' $OUT/time.txt); sys=$(awk '/ real /{print $5}' $OUT/time.txt)
    rss=$(awk '/maximum resident/{print int($1/1048576)}' $OUT/time.txt)
    echo -e "$rep\t$r\t$wall\t$(echo "$usr + $sys" | bc)\t$rss" >> $OUT/times.tsv
  done
done
rm -f $OUT/time.txt
cat $OUT/times.tsv
