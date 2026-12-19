#!/bin/bash
# A/B of the save-format paths theta-hrc carries (refactor phase 3, HRC part).
#
#   run.sh BASE_THETA NEW_THETA HAND.hrcz OUT_DIR [rounds=5]
#
# Per round and case, base and new (base first in odd rounds, new first in even ones), each case a fresh process under /usr/bin/time -l:
#   conv_theta  theta convert HAND.hrcz x.theta                (hrcz read + .theta f32 write)
#   conv_s16    theta convert HAND.hrcz x.theta --precision strategy16
#   conv_hrcz   theta convert HAND.theta x.hrcz                 (.theta read + hrcz write)
#   load_hrcz   theta load HAND.hrcz                           (whole hand into a Monte Carlo solver)
#   load_theta  theta load HAND.theta
#   node_hrcz   theta load HAND.hrcz --node 20000              (one node through idx.dat)
#   node_theta  theta load HAND.theta --node 20000
# Fingerprint: sha256 of the written file (converts) or of stdout (loads). Writes OUT_DIR/runs.tsv.
# Takes the shared benchmark lock (/Users/kkhuong/Code/.bench_lock) as scripts/bench.sh does: waits for no
# rustc / cargo and a 1-minute load under BENCH_MAX_LOAD (3); BENCH_NO_WAIT=1 takes the lock as soon as it is free
# (on a busy machine: base and new still alternate, so the load falls on both alike; meta.txt records it).
# Settings: THETA_CACHE=off THETA_TUNE=off; HRC mode off (theta's own numbers).
set -u
BASE=$1 NEW=$2 HAND=$3 OUT=$4 ROUNDS=${5:-5}
LOCK=${BENCH_LOCK:-/Users/kkhuong/Code/.bench_lock}
MAX_LOAD=${BENCH_MAX_LOAD:-3}
export THETA_CACHE=off THETA_TUNE=off
unset THETA_COMPAT
mkdir -p "$OUT/w"
W=$OUT/w
OWNER="phase3-hrc-ab $$ $(date +%s)"
release_lock() { [ "$(cat "$LOCK/owner" 2>/dev/null)" = "$OWNER" ] && rm -rf "$LOCK"; }
while true; do
  if [ -n "${BENCH_NO_WAIT:-}" ]; then mkdir "$LOCK" 2>/dev/null && break; sleep 15; continue; fi
  if ! pgrep -q rustc && ! pgrep -qx cargo; then
    load=$(sysctl -n vm.loadavg | awk '{print $2}')
    if awk "BEGIN {exit !($load < $MAX_LOAD)}" && mkdir "$LOCK" 2>/dev/null; then
      if pgrep -q rustc; then rmdir "$LOCK"; else break; fi
    fi
  fi
  sleep 15
done
echo "$OWNER" > "$LOCK/owner"
trap release_lock EXIT
trap 'release_lock; exit 130' INT TERM
echo "lock taken $(date +%T), load $(sysctl -n vm.loadavg)" | tee "$OUT/meta.txt"
sw_vers >> "$OUT/meta.txt" 2>/dev/null; sysctl -n machdep.cpu.brand_string >> "$OUT/meta.txt"
echo "base $BASE ($(shasum -a 256 "$BASE" | cut -c1-16))" >> "$OUT/meta.txt"
echo "new  $NEW ($(shasum -a 256 "$NEW" | cut -c1-16))" >> "$OUT/meta.txt"
echo "hand $HAND ($(stat -f %z "$HAND") bytes)" >> "$OUT/meta.txt"
THETA_FILE=$W/hand.theta
"$NEW" convert "$HAND" "$THETA_FILE" > /dev/null
printf 'round\tbuild\tcase\twall_s\tcpu_s\trss_mb\tfootprint_mb\tfingerprint\n' > "$OUT/runs.tsv"
one() { # build bin case
  local b=$1 bin=$2 c=$3 out=$W/out.txt file=""
  rm -f "$W/x.theta" "$W/x.hrcz"
  case $c in
    conv_theta) set -- "$bin" convert "$HAND" "$W/x.theta"; file=$W/x.theta ;;
    conv_s16) set -- "$bin" convert "$HAND" "$W/x.theta" --precision strategy16; file=$W/x.theta ;;
    conv_hrcz) set -- "$bin" convert "$THETA_FILE" "$W/x.hrcz"; file=$W/x.hrcz ;;
    load_hrcz) set -- "$bin" load "$HAND" ;;
    load_theta) set -- "$bin" load "$THETA_FILE" ;;
    node_hrcz) set -- "$bin" load "$HAND" --node 20000 ;;
    node_theta) set -- "$bin" load "$THETA_FILE" --node 20000 ;;
  esac
  /usr/bin/time -l "$@" > "$out" 2> "$W/time.txt" || { echo "FAILED $b $c"; cat "$W/time.txt"; }
  local wall user sys rss fp fprint
  wall=$(awk '/ real /{print $1}' "$W/time.txt")
  user=$(awk '/ real /{print $3}' "$W/time.txt")
  sys=$(awk '/ real /{print $5}' "$W/time.txt")
  rss=$(awk '/maximum resident set size/{printf "%.1f", $1/1048576}' "$W/time.txt")
  fp=$(awk '/peak memory footprint/{printf "%.1f", $1/1048576}' "$W/time.txt")
  if [ -n "$file" ]; then fprint=$(shasum -a 256 "$file" | cut -c1-16); else fprint=$(grep -v -i -e 'seconds' -e ' ms' "$out" | shasum -a 256 | cut -c1-16); fi
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$r" "$b" "$c" "$wall" "$(awk "BEGIN{print $user+$sys}")" "$rss" "$fp" "$fprint" >> "$OUT/runs.tsv"
}
CASES="conv_theta conv_s16 conv_hrcz load_hrcz load_theta node_hrcz node_theta"
for r in $(seq 1 "$ROUNDS"); do
  for c in $CASES; do
    if [ $((r % 2)) = 1 ]; then one base "$BASE" $c; one new "$NEW" $c; else one new "$NEW" $c; one base "$BASE" $c; fi
  done
done
rm -rf "$W"
echo "done $(date +%T)" >> "$OUT/meta.txt"
