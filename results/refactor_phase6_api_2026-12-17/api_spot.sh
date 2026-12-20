#!/bin/bash
# API-level spot check of the postflop session move (refactor phase 6 API audit): postflop_solve through the API
# (theta call, with a .theta save) and reopening the saved solve (postflop_load), alternately on two builds.
#   api_spot.sh BASE_THETA NEW_THETA OUT_DIR [REPS]
# Run under the benchmark lock (the caller takes it). Times from /usr/bin/time -l; answers compared after masking
# times, memory and paths.
set -u
base=$1 new=$2 out=$3 reps=${4:-3}
mkdir -p "$out"
export THETA_CACHE=off THETA_TUNE=off
BB='22-99,A2s-AJs,K2s-KJs,Q5s-QJs,J7s-JTs,T7s+,97s+,86s+,75s+,64s+,54s,A2o-AJo,K9o-KJo,QTo+,JTo'
BTN='22+,A2s+,K2s+,Q4s+,J7s+,T7s+,97s+,86s+,75s+,65s,54s,A2o+,K9o+,QTo+,JTo'
solve() { printf '{"board":"Kh7d2c5s","pot":1000,"stack":2000,"oop_range":"%s","ip_range":"%s","accuracy":0.3,"max_iterations":400,"threads":8,"save":"%s"}' "$BB" "$BTN" "$1"; }
printf 'side\trep\top\twall_s\tcpu_s\trss_bytes\n' > "$out/runs.tsv"
one() {  # side rep op args
  local side=$1 r=$2 op=$3 args=$4 bin
  [ "$side" = base ] && bin=$base || bin=$new
  /usr/bin/time -l "$bin" --json call "$op" "$args" > "$out/$side.$op.$r.json" 2> "$out/$side.$op.$r.time"
  local real user sys rss
  real=$(awk '/ real /{print $1}' "$out/$side.$op.$r.time")
  user=$(awk '/ real /{print $3}' "$out/$side.$op.$r.time")
  sys=$(awk '/ real /{print $5}' "$out/$side.$op.$r.time")
  rss=$(awk '/maximum resident set size/{print $1}' "$out/$side.$op.$r.time")
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$side" "$r" "$op" "$real" "$(echo "$user + $sys" | bc)" "$rss" >> "$out/runs.tsv"
}
for r in $(seq 1 "$reps"); do
  if [ $((r % 2)) = 1 ]; then order="base new"; else order="new base"; fi
  for side in $order; do
    f="$out/$side.$r.theta"
    one "$side" "$r" postflop_solve "$(solve "$f")"
    one "$side" "$r" postflop_load "{\"file\":\"$f\"}"
    rm -f "$f"
  done
done
cat "$out/runs.tsv"
