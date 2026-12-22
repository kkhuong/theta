#!/bin/bash
# Leaf-net labels, GPU vs CPU (results/gpu_speed_2026-12-20): the same spots (LEAFNET_OFFSET 9,900,000, outside every
# production range) solved by leafnet_data on the CPU (16-bit, one thread) and with LEAFNET_DEVICE=gpu (f32 on Metal),
# N FGS and N ICM spots each, then compare.py. Not a timing (seconds are indicative only).
#   BIN=.../examples bash label_check.sh [N]      (from this folder)
set -u
BIN=${BIN:?BIN: the examples folder with leafnet_data built --features gpu}
N=${1:-15}
O=${OUT:-raw}; mkdir -p $O
for mode in FGS ICM; do
  m=$(echo $mode | tr A-Z a-z)
  env THETA_THREADS=1 LEAFNET_$mode=1 LEAFNET_OFFSET=9900000 nice -n 20 $BIN/leafnet_data $O/${m}_cpu.jsonl $N 2> $O/${m}_cpu.log &
  env THETA_THREADS=1 LEAFNET_$mode=1 LEAFNET_OFFSET=9900000 LEAFNET_DEVICE=gpu nice -n 20 $BIN/leafnet_data $O/${m}_gpu.jsonl $N 2> $O/${m}_gpu.log
  wait
done
snake compare.py $O/fgs_cpu.jsonl $O/fgs_gpu.jsonl $O/icm_cpu.jsonl $O/icm_gpu.jsonl | tee $O/compare.txt
