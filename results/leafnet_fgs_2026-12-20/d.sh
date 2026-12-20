#!/bin/bash
# A data pod (README "Step 2"): checks the uploaded nets against the exact ICM test spots and the FGS eval ends
# (/opt/in: tour_*.tdat, eval_*.jsonl, then `ready`), makes MINUTES of training data (data.sh), and trains the
# tournament net v1 on the ICM net's data, the earlier FGS smoke spots, this pod's spots and any uploaded data_*.jsonl,
# at fractions 0.25 / 0.5 / 1 of the training spots, each checked against both test sets.
#   bash d.sh MINUTES WORKERS_FGS WORKERS_ICM [train]      (from the checkout, BIN and OUT set)
set -x
D=results/leafnet_fgs_2026-12-20
R=results
for _ in $(seq 1 90); do [ -f /opt/in/ready ] && break; sleep 10; done
E=""; for f in /opt/in/eval_*.jsonl; do [ -f "$f" ] && E=${E:+$E,}$f; done
cp $R/gtopen2_2026-12-16/leafnet_icm/truth_icm.jsonl $OUT/truth_icm.jsonl
for n in /opt/in/tour_*.tdat; do
  b=$(basename $n .tdat)
  LEAFNET_TOUR_NET=$n $BIN/leafnet_icm_eval $OUT/truth_icm.jsonl 9 8 crates/theta-preflop/data/leafnet_icm.tdat > $OUT/icm_eval_$b.txt 2>&1
done
bash $D/data.sh $1 $2 $3
[ "${4:-}" = train ] || exit 0
# Other pods' data (pod.sh put ... /opt/in/data_*.jsonl, then `data_ready`), for up to 30 minutes.
for _ in $(seq 1 180); do [ -f /opt/in/data_ready ] && break; sleep 10; done
DATA=$R/gtopen2_2026-12-16/leafnet_icm/data_icm.jsonl,$R/leafnet_2026-12-14/data.jsonl,$R/leafnet_2026-12-14/data_bench.jsonl
for f in $OUT/data_*.jsonl /opt/in/data_*.jsonl; do [ -s "$f" ] && DATA=$DATA,$f; done
for frac in 0.25 0.5 1.0; do
  LEAFNET_TOUR=1 LEAFNET_FRACTION=$frac $BIN/leafnet_train $DATA $OUT/tour_v1_$frac.tdat 40 5 48 > $OUT/tour_v1_$frac.log 2>&1
  LEAFNET_TOUR_NET=$OUT/tour_v1_$frac.tdat $BIN/leafnet_icm_eval $OUT/truth_icm.jsonl 9 8 crates/theta-preflop/data/leafnet_icm.tdat > $OUT/icm_eval_v1_$frac.txt 2>&1
  [ -n "$E" ] && $BIN/leafnet_tour_eval $E $OUT/tour_v1_$frac.tdat > $OUT/tour_eval_v1_$frac.txt 2>&1
done
