#!/usr/bin/env bash
# The runs of gpu_crossover_session.sh: gpu_crossover_jobs.sh OUTDIR EXAMPLES. ITERS, REPS, THREADS, SPOTS2, CLASSES shorten a trial.
set -uo pipefail
OUT=$1; BIN=$2
# Never more threads than the container's CPU quota: a throttled CPU would make the GPU look better than it is.
q=$(awk '{ if ($1 != "max") print int($1 / $2) }' /sys/fs/cgroup/cpu.max 2>/dev/null)
[ -n "$q" ] || q=$(( $(cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us 2>/dev/null || echo -1) / 100000 ))
[ "$q" -gt 0 ] || q=$(nproc)
if [ "$q" -ge 16 ]; then some="8 16"; elif [ "$q" -ge 8 ]; then some="8 4"; else some="$q 4"; fi
echo "cpu quota $q, threads ${THREADS:-$some}" | tee "$OUT/threads.txt"
for th in ${THREADS:-$some}; do
  export RAYON_NUM_THREADS=$th
  # A typical solve is a few hundred iterations; the small trees also at 50, where set-up weighs most.
  for c in ${CLASSES:-river_jam river_narrow river river_wide river_mid river_big turn_check turn_jam turn_river turn_narrow turn_mid turn}; do
    for n in ${ITERS:-50 300}; do
      case $c in turn) n=$((n / 3)) ;; esac
      RACE=$n REPS=${REPS:-5} timeout 150 "$BIN/gpu3_cubecl_bench" "$c" 2>&1 | sed -n 's/^RACE //p' >> "$OUT/race3.jsonl"
    done
  done
  for s in ${SPOTS2:-river_polar river river_big river_wide turn turn_big flop}; do
    SOLVES=${REPS:-3} timeout 200 "$BIN/gpu_profile" "$s" solve cpusolve >> "$OUT/solve2.jsonl" 2>&1
  done
done
