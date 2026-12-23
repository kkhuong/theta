#!/bin/bash
# The morning after the Mac data run (results/datagen_fast_2026-12-20 "Mac plan"): trains the tournament net v3 on every
# tournament spot so far (pods + mac_data/) at fractions 0.25 / 0.5 / 1 (the learning curve), 60 epochs, 5 nets x 48,
# as v2e60 was, under nice -n 20 on at most 6 threads; checks each on the step-2 sets (train.sh) and the full net on the
# fresh sets no choice saw: the 22 new FGS ends (pod_testA + pod_testB eval_new) and the 24 new ICM spots
# (n 9,000,009-9,000,032, 8 flops; their exact solves reused from pod_testB/truth_icm.jsonl). Ships nothing.
#   bash mac_train.sh      (from theta/; BIN = release examples with leafnet_train, leafnet_icm_eval, leafnet_tour_eval)
set -u
D=results/leafnet_fgs_2026-12-20; O=$D/train_v3
BIN=${BIN:-$HOME/Code/.theta-target-datagen/release/examples}
export BIN THETA_THREADS=6 RAYON_NUM_THREADS=6 EPOCHS=${EPOCHS:-60}
mkdir -p $O
echo "$(date): $(cat $D/mac_data/data_*.jsonl 2>/dev/null | wc -l) Mac spots" | tee $O/run.txt
nice -n 20 bash $D/train.sh $O v3 2>&1 | tee -a $O/run.txt
N=$O/tour_v3_1.0.tdat
nice -n 20 $BIN/leafnet_tour_eval $D/pod_testA/eval_new.jsonl,$D/pod_testB/eval_new.jsonl $N > $O/fresh_fgs_22.txt 2>&1
cp $D/pod_testB/truth_icm.jsonl $O/truth_icm33.jsonl
# Its lines were solved before truth lines recorded their settings (8 flops, the default target and iteration cap,
# SPR range 15): LEAFNET_LEGACY_TRUTH=1 reuses them; leafnet_icm_eval still checks each line's SPR.
LEAFNET_LEGACY_TRUTH=1 LEAFNET_OFFSET=9000009 LEAFNET_TOUR_NET=$N nice -n 20 $BIN/leafnet_icm_eval $O/truth_icm33.jsonl 24 8 crates/theta-preflop/data/leafnet_icm.tdat > $O/fresh_icm_24.txt 2>&1
echo "fresh FGS (22 ends): $(grep 'tournament net (FGS curve)' $O/fresh_fgs_22.txt)" | tee -a $O/run.txt
echo "fresh ICM (24 spots): $(grep 'tournament net whole' $O/fresh_icm_24.txt)" | tee -a $O/run.txt
echo "$(date): done" | tee -a $O/run.txt
