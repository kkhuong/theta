#!/bin/bash
# The leaf-net training data on the Mac instead of Runpod (results/datagen_fast_2026-12-20, "Mac plan"): free, unattended,
# resumable. Half the workers FGS, half ICM, one solver thread each, all under nice -n 20.
#   [GPU=0|1] bash results/leafnet_fgs_2026-12-20/mac_data.sh night|day|max   (or switch live with mac_mode.sh)      (from theta/, BIN = release examples folder)
# night: 8 workers (8 threads of 11 cores) until 08:00; day (the owner playing): 4 workers until 22:00; max (the whole Mac,
# the owner 2026-12-20): 10 workers until 08:00 (UNTIL=HH:MM to change). Each mode has its
# own spot numbers (night FGS 6,000,000 / ICM 7,000,000; day 6,500,000 / 7,500,000) and its own files in mac_data/, so
# the two never collide, and the worker count of a mode is fixed (WORKERS file): a spot's number decides the spot, and
# a resumed worker goes on after its own last line, so re-running the same mode next time continues where it stopped.
# Safe to stop at any moment (kill, reboot, lid): at most the spots being solved are lost; a half-written line is
# dropped on resume. leafnet_data itself waits while: PAUSE exists in mac_data/ (bench timing), `theta tune` runs, swap
# grew 256 MB in a minute, memory is under 10 % free, the disk has under 25 GB free. A worker peaks at about 1.1 GB.
# Train on it as on pod data: train.sh picks up mac_data/data_*.jsonl.
# Before any worker starts, scripts/leafnet_preflight.sn checks the plan (no accuracy test spot, no spot made twice,
# the other modes' numbers included) and the files being resumed; DRY=1 runs only the check.
# GPU workers (results/gpu_speed_2026-12-20): GPU_WORKERS (default 1) more leafnet_data processes with LEAFNET_DEVICE=gpu
# solve their flops on the Mac's GPU (Metal, f32; labels within the solve's 2 % accuracy of the CPU's). Opt-in in every
# mode (GPU=1) until results/gpu_speed_2026-12-20/leafnet's throughput run shows they add spots per hour. They need a leafnet_data built with
# --features gpu (GPU_BIN, default BIN; one without it stops at once). Their spot numbers are their own whatever the
# mode (FGS 9,200,000, ICM 9,500,000: never 9,000,000-9,099,999, the accuracy test spots; worker k makes FGS when k is even, ICM when odd), in mac_data/data_{fgs,icm}_gpu_w*.jsonl,
# so they never repeat a CPU worker's spot, and they resume after their own last line in any mode (GPU_WORKERS is fixed
# by the WORKERS_gpu file like a mode's count).
set -u
D=results/leafnet_fgs_2026-12-20
O=$D/mac_data; mkdir -p $O
BIN=${BIN:-$HOME/Code/.theta-target-datagen/release/examples}
case ${1:?night, day or max} in
  night) w=${WORKERS:-8}; fo=6000000; io=7000000; until=08:00 ;;
  day) w=${WORKERS:-4}; fo=6500000; io=7500000; until=22:00 ;;
  max) w=${WORKERS:-10}; fo=8000000; io=8500000; until=${UNTIL:-08:00} ;;  # the whole Mac: 10 of 11 cores (the owner 2026-12-20); GPU=1 adds the GPU
  *) echo "night, day or max"; exit 1 ;;
esac
gpu=${GPU:-${gpu_default:-0}}
if [ -f $O/WORKERS_$1 ] && [ "$(cat $O/WORKERS_$1)" != "$w" ]; then
  echo "mode $1 was started with $(cat $O/WORKERS_$1) workers; resume with WORKERS=$(cat $O/WORKERS_$1) (spot numbers depend on it)"; exit 1
fi
stop=$(date -j -f "%H:%M" "$until" +%s)
[ "$stop" -le "$(date +%s)" ] && stop=$(( stop + 86400 ))
half=$(( w / 2 ))
# The plan first (kind offset worker workers count file, then the worker's environment), checked by
# scripts/leafnet_preflight.sn before any worker starts: no accuracy test spot, no spot made twice (a WORKERS override
# can run one mode into another's numbers), and the files being resumed hold only clean labels. DRY=1: check and stop.
PLAN=""; LAUNCH=""
add() {  # kind offset worker workers file bin env...
  local kind=$1 off=$2 k=$3 n=$4 f=$5 b=$6; shift 6
  PLAN="$PLAN$kind $off $k $n 100000 $f.jsonl
"
  LAUNCH="$LAUNCH$f|$b|$*
"
}
for k in $(seq 0 $(( half - 1 ))); do
  add fgs $fo $k $half $O/data_fgs_$1_w$k $BIN "THETA_THREADS=1 LEAFNET_STOP_AT=$stop LEAFNET_FGS=1 LEAFNET_OFFSET=$fo LEAFNET_WORKER=$k LEAFNET_WORKERS=$half"
  add icm $io $k $half $O/data_icm_$1_w$k $BIN "THETA_THREADS=1 LEAFNET_STOP_AT=$stop LEAFNET_ICM=1 LEAFNET_OFFSET=$io LEAFNET_WORKER=$k LEAFNET_WORKERS=$half"
done
if [ "$gpu" = 1 ]; then
  gw=${GPU_WORKERS:-1}; GBIN=${GPU_BIN:-$BIN}
  if [ -f $O/WORKERS_gpu ] && [ "$(cat $O/WORKERS_gpu)" != "$gw" ]; then
    echo "the GPU workers were started as $(cat $O/WORKERS_gpu); resume with GPU_WORKERS=$(cat $O/WORKERS_gpu) (spot numbers depend on it)"
    gpu=0
  else
    nf=$(( (gw + 1) / 2 )); ni=$(( gw / 2 ))
    for k in $(seq 0 $(( gw - 1 ))); do
      if [ $((k % 2)) = 0 ]; then kind=FGS; j=$((k / 2)); n=$nf; off=9200000; else kind=ICM; j=$((k / 2)); n=$ni; off=9500000; fi
      lk=$(echo $kind | tr A-Z a-z)
      add $lk $off $j $n $O/data_${lk}_gpu_w$j $GBIN "THETA_THREADS=1 LEAFNET_DEVICE=gpu LEAFNET_STOP_AT=$stop LEAFNET_$kind=1 LEAFNET_OFFSET=$off LEAFNET_WORKER=$j LEAFNET_WORKERS=$n"
    done
  fi
fi
# The other modes' workers too (their files, if any, at the worker counts they were started with): a spot this run
# makes must not be one they made.
for m in night day max; do
  [ "$m" = "$1" ] && continue
  [ -f $O/WORKERS_$m ] || continue
  mw=$(cat $O/WORKERS_$m); mh=$(( mw / 2 ))
  case $m in night) mf=6000000; mi=7000000 ;; day) mf=6500000; mi=7500000 ;; max) mf=8000000; mi=8500000 ;; esac
  for k in $(seq 0 $(( mh - 1 ))); do
    PLAN="${PLAN}fgs $mf $k $mh 100000 $O/data_fgs_${m}_w$k.jsonl
icm $mi $k $mh 100000 $O/data_icm_${m}_w$k.jsonl
"
  done
done
SNAKE=${SNAKE:-snake}
# The program itself: there, and not older than the code it is built from (an old build lacks the fixes since).
for b in $(printf "%s" "$LAUNCH" | cut -d'|' -f2 | sort -u); do
  [ -x "$b/leafnet_data" ] || { echo "pre-flight: no $b/leafnet_data (build it: cargo build --release -p theta-api --example leafnet_data)"; exit 1; }
  newer=$(find crates/theta-api/examples/leafnet_data.rs crates/theta-api/examples/leafnet_spots crates/theta-preflop/src crates/theta-postflop/src \
    -newer "$b/leafnet_data" -name '*.rs' 2>/dev/null | head -3)
  [ -n "$newer" ] && echo "pre-flight: note: $b/leafnet_data is older than $(echo $newer | tr ' ' ',') (rebuild unless that is meant)"
done
printf "%s" "$PLAN" | $SNAKE scripts/leafnet_preflight.sn plan || { echo "pre-flight: the plan fails (above); nothing started"; exit 1; }
existing=$(printf "%s" "$PLAN" | awk '{print $6}' | while read -r f; do [ -s "$f" ] && echo "$f"; done)
if [ -n "$existing" ]; then
  # shellcheck disable=SC2086
  $SNAKE scripts/leafnet_preflight.sn data $existing || { echo "pre-flight: the data so far fails (above); nothing started"; exit 1; }
fi
[ "${DRY:-0}" = 1 ] && { printf "%s" "$PLAN"; exit 0; }
echo "$w" > $O/WORKERS_$1
[ "$gpu" = 1 ] && echo "$gw" > $O/WORKERS_gpu
# A here-string, not a pipe: the workers stay this shell's children for the `wait` below.
while IFS='|' read -r f b vars; do
  [ -z "$f" ] && continue
  # shellcheck disable=SC2086
  env $vars nice -n 20 $b/leafnet_data $f.jsonl 100000 >> $f.log 2>&1 &
done <<< "$LAUNCH"
wait
echo "$(date): mac_data $1: $(cat $O/data_*.jsonl 2>/dev/null | wc -l) spots in all"
