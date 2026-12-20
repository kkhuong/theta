#!/bin/bash
# Slot b's A/B runs of results/speed_fgs_icm_2026-12-16 (release builds, bench.sh ab under the lock).
#   ab_b.sh exp1 | exp3
# BASE: main's theta code + the bench tooling; exp1-bin: + experiment 1 (exp1_sum_order.patch); exp3-bin: + the DE-ICM window.
set -u
T=/Users/kkhuong/Code/.theta-target-b
THETA=/Users/kkhuong/code-wt-theta-b/theta
R=$THETA/results/speed_fgs_icm_2026-12-16
case $1 in
  exp1) exec "$THETA/scripts/bench.sh" ab "$T/base-bin" "$T/exp1-bin" "$R/exp1_ab" --reps 5 \
          --only nash6,conc_nash6_4,fgs_ft6_1,fgs_ft9_1,fgs_ft8nl_1,fgs_ft6ko_1,fgs_ft6_2,fgs_ft6ko_2,fgs_ft8nl_2,fgs_ft9_2,fgs_ft6_3 ;;
  exp3) exec "$THETA/scripts/bench.sh" ab "$T/base-bin" "$T/exp3-bin" "$R/exp3_ab" --reps 7 --only mtt150,mtt1000 ;;
  *) echo "usage: ab_b.sh exp1|exp3" >&2; exit 2 ;;
esac
