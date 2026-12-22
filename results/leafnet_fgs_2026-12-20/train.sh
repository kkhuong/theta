#!/bin/bash
# The tournament net (README "Step 2"): trained on every tournament spot of this folder (the pods' FGS and ICM data),
# the ICM net's 100 ICM spots and the chip net's 204 chip spots, at fractions 0.25 / 0.5 / 1 of the training spots
# (held-out positions fixed), each checked against the 9 exact ICM test spots and the 28 FGS-exact ends.
#   BIN=<release examples folder> bash results/leafnet_fgs_2026-12-20/train.sh OUT_DIR TAG     (from theta/)
set -u
BIN=${BIN:-$HOME/Code/.theta-target-leaffgs/release/examples}
O=$1; T=$2; mkdir -p $O
D=results/leafnet_fgs_2026-12-20; R=results
DATA=$R/gtopen2_2026-12-16/leafnet_icm/data_icm.jsonl,$R/leafnet_2026-12-14/data.jsonl,$R/leafnet_2026-12-14/data_bench.jsonl
for f in $D/pod_s2/data_fgs_w*.jsonl $D/pod_d1/data_*.jsonl $D/pod_t1/data_*.jsonl $D/pod_big*/data_*.jsonl $D/mac_data/data_*.jsonl; do [ -s "$f" ] && DATA=$DATA,$f; done
E=$D/pod1/eval.jsonl,$D/pod3/eval.jsonl,$D/pod_s2/eval.jsonl
cp $R/gtopen2_2026-12-16/leafnet_icm/truth_icm.jsonl $O/truth_icm.jsonl
# Its lines were solved before truth lines recorded their settings (8 flops, the default target and iteration cap,
# SPR range 15): LEAFNET_LEGACY_TRUTH=1 reuses them; leafnet_icm_eval still checks each line's SPR.
for frac in ${FRACTIONS:-0.25 0.5 1.0}; do
  LEAFNET_TOUR=1 LEAFNET_FRACTION=$frac $BIN/leafnet_train $DATA $O/tour_${T}_$frac.tdat ${EPOCHS:-40} ${NETS:-5} ${HIDDEN:-48} > $O/tour_${T}_$frac.log 2>&1
  LEAFNET_LEGACY_TRUTH=1 LEAFNET_TOUR_NET=$O/tour_${T}_$frac.tdat $BIN/leafnet_icm_eval $O/truth_icm.jsonl 9 8 crates/theta-preflop/data/leafnet_icm.tdat > $O/icm_eval_${T}_$frac.txt 2>&1
  $BIN/leafnet_tour_eval $E $O/tour_${T}_$frac.tdat > $O/tour_eval_${T}_$frac.txt 2>&1
  echo "$T $frac: $(grep -h 'left out: a share' $O/tour_${T}_$frac.log) | $(grep -h '^ensemble' $O/tour_${T}_$frac.log)"
  echo "   ICM truth: $(grep 'tournament net whole' $O/icm_eval_${T}_$frac.txt)"
  echo "   FGS ends:  $(grep 'tournament net (FGS curve)' $O/tour_eval_${T}_$frac.txt)"
done
