#!/bin/bash
# Leaf-net spots per hour (results/gpu_speed_2026-12-20): for each configuration, fresh files and the same spot numbers
# (LEAFNET_OFFSET 9,700,000 FGS / 9,750,000 ICM for the CPU workers, 9,800,000 FGS / 9,850,000 ICM for the GPU
# workers, outside every production range), MIN minutes, then the lines written. Configurations: GPU worker alone;
# 8 CPU workers (4 FGS, 4 ICM, one thread each, as the night run); 8 CPU + 1 GPU; 8 CPU + 2 GPU (FGS, ICM).
# All under nice -n 20 as mac_data.sh runs them. A timing: run under scripts/bench.sh lock --quiet, with no data run.
#   BIN=.../release/examples bash throughput.sh [MIN]     (leafnet_data built --release --features gpu)
set -u
BIN=${BIN:?BIN: release examples folder with leafnet_data (--features gpu)}
MIN=${1:-20}
O=${OUT:-raw/throughput}; mkdir -p $O
run() {  # name cpu_workers gpu_workers
  local name=$1 cw=$2 gw=$3 d=$O/$1; rm -rf $d; mkdir -p $d
  local stop=$(( $(date +%s) + MIN * 60 )) half=$(( cw / 2 ))
  for k in $(seq 0 $(( half - 1 ))); do
    env THETA_THREADS=1 LEAFNET_STOP_AT=$stop LEAFNET_FGS=1 LEAFNET_OFFSET=9700000 LEAFNET_WORKER=$k LEAFNET_WORKERS=$half \
      nice -n 20 $BIN/leafnet_data $d/fgs_cpu_w$k.jsonl 100000 2> $d/fgs_cpu_w$k.log &
    env THETA_THREADS=1 LEAFNET_STOP_AT=$stop LEAFNET_ICM=1 LEAFNET_OFFSET=9750000 LEAFNET_WORKER=$k LEAFNET_WORKERS=$half \
      nice -n 20 $BIN/leafnet_data $d/icm_cpu_w$k.jsonl 100000 2> $d/icm_cpu_w$k.log &
  done
  for k in $(seq 0 $(( gw - 1 ))); do
    if [ $((k % 2)) = 0 ]; then kind=FGS; off=9800000; else kind=ICM; off=9850000; fi
    env THETA_THREADS=1 LEAFNET_DEVICE=gpu LEAFNET_STOP_AT=$stop LEAFNET_$kind=1 LEAFNET_OFFSET=$off \
      nice -n 20 $BIN/leafnet_data $d/gpu_w$k.jsonl 100000 2> $d/gpu_w$k.log &
  done
  local t0=$(date +%s); wait; local t=$(( $(date +%s) - t0 ))
  local c=$(cat $d/*cpu*.jsonl 2>/dev/null | wc -l | tr -d ' ') g=$(cat $d/gpu*.jsonl 2>/dev/null | wc -l | tr -d ' ')
  echo "$name: $cw CPU + $gw GPU workers, $t s: CPU $c spots, GPU $g spots, total $(( c + g )); $(echo "scale=1; ($c + $g) * 3600 / $t" | bc) spots/hour (CPU $(echo "scale=1; $c * 3600 / $t" | bc), GPU $(echo "scale=1; $g * 3600 / $t" | bc))"
}
{
echo "# $(date) $(sysctl -n machdep.cpu.brand_string); load $(sysctl -n vm.loadavg); $MIN min per configuration"
run gpu1 0 1
run cpu8 8 0
run cpu8_gpu1 8 1
run cpu8_gpu2 8 2
} 2>&1 | tee -a $O/summary.txt
