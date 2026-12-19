#!/bin/bash
# The engine-level variant grid of the README ("Exploration"): theta-postflop's warm_bench example on GTO Wizard-menu
# turns, f32, exploitability checked every 10 iterations, to 0.2 % of the pot; analyze.sn reads the iterations to 0.5,
# 0.3 and 0.2 % from each run's checks.
#   cargo build --release -p theta-postflop --example warm_bench
#   results/warm_start_2026-12-18/engine/run_variants.sh BIN OUT.jsonl; snake analyze.sn OUT.jsonl
# The variants were first run with a temporary switch (THETA_WARM_NEAR=split|copy, in the jsonl's names) and the
# example's first defaults (sums on: `nosums` in the names); the flags below give the same settings with today's
# example (defaults = theta_postflop::warm::WarmOptions::default(): regrets, weight 0.3, no sums, no split).
# turn_variants.jsonl was made with the first coarse rule (the size nearest the geometric middle, ties to the larger);
# turn_keep.jsonl and everything after it with Fast mode's rule (the middle size, the lower of two), today's
# `coarse_sizes`, which picks a different raise size on these menus: rerun, the numbers move accordingly.
B=$1; OUT=$2
for board in Ks7d2c4h Qs8s3sTd 6h5h4cKd QhJhTc2s Ah9d4c7s; do
  echo "{\"board\":\"$board\",\"variant\":\"cold\",\"r\":$($B turn_gtow --board $board --only cold --target 0.2 2>/dev/null)}" >> $OUT
  for v in "--split --weight 1 --sums --coarse-target 0.4" "--split --weight 0.3 --sums --coarse-target 2" "--weight 0.3 --coarse-target 2" \
           "--weight 0.3 --coarse-target 6" "--weight 1 --sums --coarse-target 2" "--split --weight 0.3 --coarse-target 6" \
           "--weight 0.1 --coarse-target 6"; do
    echo "{\"board\":\"$board\",\"variant\":\"$v\",\"r\":$($B turn_gtow --board $board --only warm $v --target 0.2 2>/dev/null)}" >> $OUT
  done
done
