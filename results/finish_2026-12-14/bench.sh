#!/bin/bash
# GPU vs CPU benchmark (theta-postflop example gpu_bench, --features gpu): 3 repeats of each case.
B=${B:-target-finish/release/examples/gpu_bench}
for c in "river 200 plain" "river 200 icm" "river 100 exact" "turn 100 plain" "turn 100 icm" "turn 30 exact" "flop 10 plain"; do
  for r in 1 2 3; do $B $c; done
done
