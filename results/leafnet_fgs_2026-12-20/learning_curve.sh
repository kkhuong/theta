#!/bin/bash
# Learning curves for the data estimate (README "How much data"): the chip net on its 2,856 single-flop spots and the
# ICM net on its 100 ICM spots (+ the 204 chip spots it ships with), trained on fractions of the training spots
# (LEAFNET_FRACTION; held-out positions fixed), errors on the held-out spots and, for the ICM net, against the 9 exact
# 8-flop ICM test spots (leafnet_icm_eval, solves cached in truth_icm.jsonl: no new solves).
# Run under scripts/bench.sh lock from theta/; BIN = a release build's examples folder.
set -u
BIN=${BIN:-$HOME/Code/.theta-target-leaffgs/release/examples}
R=results; O=${OUT:-results/leafnet_fgs_2026-12-20}/learning_curve; mkdir -p $O
CHIP=$R/leafnet_2026-12-14/data.jsonl,$R/leafnet_2026-12-14/data_bench.jsonl,$R/leafnet_2026-12-14/data_v2.jsonl
ICM=$R/gtopen2_2026-12-16/leafnet_icm/data_icm.jsonl,$R/leafnet_2026-12-14/data.jsonl,$R/leafnet_2026-12-14/data_bench.jsonl
for f in 0.1 0.25 0.5 1.0; do
  LEAFNET_FRACTION=$f $BIN/leafnet_train $CHIP $O/chip_$f.tdat 30 3 48 > $O/chip_$f.log 2>&1
  echo "chip $f: $(grep -E '^ensemble' $O/chip_$f.log)"
done
for f in 0.25 0.5 1.0; do
  LEAFNET_FRACTION=$f $BIN/leafnet_train $ICM $O/icm_$f.tdat 40 5 48 > $O/icm_$f.log 2>&1
  cp $R/gtopen2_2026-12-16/leafnet_icm/truth_icm.jsonl $O/truth_icm_copy.jsonl
  $BIN/leafnet_icm_eval $O/truth_icm_copy.jsonl 9 8 $O/icm_$f.tdat > $O/icm_eval_$f.txt 2>&1
  echo "icm $f: $(grep -E '^held-out ICM' $O/icm_$f.log) | $(grep 'ICM net' $O/icm_eval_$f.txt | head -1)"
done
