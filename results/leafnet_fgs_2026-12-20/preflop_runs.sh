#!/bin/bash
# Preflop effect of tournament flop payoffs (README "Preflop effect"): `nash` under FGS with realization (chip solves
# mapped onto the prize-money swing), realization with `tournament: true` (flop solves paid the FGS value of the stacks
# after the hand) and the bucket model, for the cases given. Run from theta/ with THETA (the theta program) and OUT.
set -u
D=results/leafnet_fgs_2026-12-20
for c in "$@"; do
  for v in ${VARIANTS:-chip tournament basic}; do
    t0=$(date +%s)
    $THETA --json call nash "$(cat $D/preflop_${c}_$v.json)" > $OUT/nash_${c}_$v.json 2> $OUT/nash_${c}_$v.log
    echo "$c $v: exit $? $(( $(date +%s) - t0 )) s"
  done
done
