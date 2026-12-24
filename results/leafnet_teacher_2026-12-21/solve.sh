#!/bin/bash
# The solves of the teacher-label A/B (README.md), on a pod or the Mac: one spot per process, one thread each, P at a
# time. Resumable: a finished spot's file is skipped. Order: per spot the teacher label and the extra flops together,
# a held-out truth spot after every 8, so a cut-off run still leaves whole pairs.
#   BIN=<release examples folder> OUT=<folder> P=<processes> bash solve.sh       (from theta/)
# SPOTS (200) from 2,000,000: ICM spots whose normal labels (1 flop, 2 % / 60) exist. TRUTH (24) from 9,000,000.
# Rounding: the existing normal labels were solved with 16-bit sums rounded to nearest (the default until 9611a39), so
# the extra flops are too; that rounding stalls at 0.3-0.65 % of the pot, so teacher and truth use today's stochastic default.
# STOP_AT (unix seconds): no new spot after it.
set -u
: "${BIN:?}" "${OUT:?}" "${P:?}"
SPOTS=${SPOTS:-200}; TRUTH=${TRUTH:-24}; export BIN OUT STOP_AT=${STOP_AT:-9999999999}
export TEACHER_TARGET=${TEACHER_TARGET:-0.3} TEACHER_MAXIT=${TEACHER_MAXIT:-200}
export THETA_THREADS=1 RAYON_NUM_THREADS=1 LEAFNET_ICM=1 LEAFNET_MIN_DISK_GB=${LEAFNET_MIN_DISK_GB:-25}
mkdir -p $OUT/teacher $OUT/flops23 $OUT/truth $OUT/log
one() {
  k=$1; n=$2; f=$OUT/$k/$n.jsonl; [ -s $f ] && exit 0
  [ $(date +%s) -ge $STOP_AT ] && exit 0
  case $k in
    teacher) LEAFNET_LABEL=teacher LEAFNET_TARGET=$TEACHER_TARGET LEAFNET_MAXIT=$TEACHER_MAXIT LEAFNET_OFFSET=$n $BIN/leafnet_data $f.part 1 ;;
    flops23) THETA_STOCHASTIC_ROUNDING=0 LEAFNET_LABEL=flops LEAFNET_FLOPS=3 LEAFNET_FLOPS_SKIP=1 LEAFNET_OFFSET=$n $BIN/leafnet_data $f.part 1 ;;
    truth) LEAFNET_TARGET=$TEACHER_TARGET LEAFNET_MAXIT=$TEACHER_MAXIT LEAFNET_OFFSET=$n $BIN/leafnet_icm_eval $f.part 1 8 ;;
  esac > $OUT/log/${k}_$n.log 2>&1
  rc=$?
  if [ $rc = 0 ] && [ -s $f.part ]; then mv $f.part $f; else echo "FAILED $k $n rc $rc"; fi
}
export -f one
for ((i = 0; i < SPOTS; i++)); do
  [ $((i % 8)) = 0 ] && [ $((i / 8)) -lt $TRUTH ] && echo "truth $((9000000 + i / 8))"
  echo "teacher $((2000000 + i))"; echo "flops23 $((2000000 + i))"
done | xargs -P $P -L 1 bash -c 'one $0 $1'
for k in teacher flops23 truth; do cat $OUT/$k/*.jsonl > $OUT/$k.jsonl 2>/dev/null; echo "$k: $(wc -l < $OUT/$k.jsonl) spots"; done
