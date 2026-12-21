#!/bin/bash
# Step 2 on a Runpod CPU pod (README "Step 2"): tests, a first tournament net from the ICM data (features from each
# spot's ICM table), its accuracy against the exact ICM test spots, a timed FGS training-data smoke, the FGS eval of
# two more cases, the nets against every FGS eval end, and the learning curves. From the checkout, BIN and OUT set.
set -x
D=results/leafnet_fgs_2026-12-20
R=results
ICM=$R/gtopen2_2026-12-16/leafnet_icm/data_icm.jsonl,$R/leafnet_2026-12-14/data.jsonl,$R/leafnet_2026-12-14/data_bench.jsonl
cargo test --release -p theta-preflop --lib realize 2>&1 | grep -E "test result|FAILED|panicked" > $OUT/tests.txt
cargo test --release -p theta-postflop --lib realize:: 2>&1 | grep -E "test result|FAILED|panicked" >> $OUT/tests.txt
t0=$(date +%s); LEAFNET_TOUR=1 $BIN/leafnet_train $ICM $OUT/tour_v0.tdat 40 5 48 > $OUT/tour_v0.log 2>&1; echo "tour_v0 train $(( $(date +%s) - t0 )) s"
cp $R/gtopen2_2026-12-16/leafnet_icm/truth_icm.jsonl $OUT/truth_icm.jsonl
LEAFNET_TOUR_NET=$OUT/tour_v0.tdat $BIN/leafnet_icm_eval $OUT/truth_icm.jsonl 9 8 crates/theta-preflop/data/leafnet_icm.tdat > $OUT/icm_eval_v0.txt 2>&1
# FGS training data, timed: 4 workers x 8 threads, 12 spots each.
t0=$(date +%s)
for w in 0 1 2 3; do
  THETA_THREADS=8 LEAFNET_FGS=1 LEAFNET_OFFSET=3000000 LEAFNET_WORKER=$w LEAFNET_WORKERS=4 $BIN/leafnet_data $OUT/data_fgs_w$w.jsonl 12 > $OUT/data_fgs_w$w.log 2>&1 &
done
wait; echo "fgs data: $(cat $OUT/data_fgs_w*.jsonl | wc -l) spots in $(( $(date +%s) - t0 )) s"
FGS_DEPTH=2 $BIN/leafnet_fgs_eval $OUT/eval.jsonl 6 3 ft_mixed,bubble_mixed > $OUT/eval.log 2>&1
# The other pods' eval files (pod.sh put), then the nets against every end.
for _ in $(seq 1 60); do [ -f /opt/in/ready ] && break; sleep 10; done
E=$OUT/eval.jsonl; for f in /opt/in/eval_*.jsonl; do [ -f "$f" ] && E=$E,$f; done
$BIN/leafnet_tour_eval $E $OUT/tour_v0.tdat > $OUT/tour_eval_v0.txt 2>&1
OUT=$OUT bash $D/learning_curve.sh > $OUT/learning_curve.txt 2>&1
