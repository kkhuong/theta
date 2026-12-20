#!/bin/bash
# Phase 3 (Pio part) A/B, all under one hold of the shared benchmark lock (/Users/kkhuong/Code/.bench_lock):
#   1. scripts/bench.sh run of the base and the new build alternately, old, new, old, new: the postflop cases (the
#      branch changes postflop and Pio code only), 2 repeats each, into ab/{old,new}_{1,2}/;
#   2. compressed_ab.sh: the 16-bit heads-up solves the suite does not run (turn_srp 3 repeats, K72r flop_srp20 1),
#      ab/compressed/;
#   3. the Pio walks through the program: tools/upi-harness/scripts/flop_srp.upi (K72r, `auto` = v4_small, 20 steps)
#      with each build's theta-upi, alternately, 2 each: wall time and the replies (timings masked), ab/upi/.
#
#   ab.sh OLD_BIN_DIR NEW_BIN_DIR
set -u
OLD=$1 NEW=$2
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
LOCK=/Users/kkhuong/Code/.bench_lock
OWNER="phase3-pio ab.sh $$ $(date +%s)"
until mkdir "$LOCK" 2>/dev/null; do sleep 30; done
echo "$OWNER" > "$LOCK/owner"
trap '[ "$(cat "$LOCK/owner" 2>/dev/null)" = "$OWNER" ] && rm -rf "$LOCK"' EXIT
trap 'exit 130' INT TERM
echo "lock taken $(date +%T), load $(sysctl -n vm.loadavg)"
# Builds stop while the lock is held; let running ones finish.
while pgrep -q rustc; do sleep 15; done
echo "no rustc $(date +%T), load $(sysctl -n vm.loadavg)"

INNER=$(mktemp -d "${TMPDIR:-/tmp}/ab_lock.XXXXXX")
run() { BENCH_LOCK="$INNER/lock" BENCH_NO_WAIT=1 "$THETA/scripts/bench.sh" run "$1" "$2" --reps 2 --only k72r,turn,river,river2k,report,play_turn,play_river,save,conc_turn4,treebuild; }
mkdir -p "$HERE/ab"
run "$OLD" "$HERE/ab/old_1"
run "$NEW" "$HERE/ab/new_1"
run "$OLD" "$HERE/ab/old_2"
run "$NEW" "$HERE/ab/new_2"

"$HERE/compressed_ab.sh" "$OLD" "$NEW" "$HERE/ab/compressed" 3 1

U="$HERE/ab/upi"; mkdir -p "$U"
printf 'build\trep\twall_s\tcpu_s\trss_bytes\tfootprint_bytes\n' > "$U/runs.tsv"
for rep in 1 2; do
  for who in old new; do
    bin=$OLD; [ $who = new ] && bin=$NEW
    t="$U/$who.$rep"
    (cd "$U" && /usr/bin/time -l "$bin/theta-upi" < "$THETA/tools/upi-harness/scripts/flop_srp.upi" > "$t.out" 2> "$t.time")
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$who" "$rep" "$(awk '/ real /{print $1}' "$t.time")" "$(awk '/ real /{print $3 + $5}' "$t.time")" \
      "$(awk '/maximum resident set size/{print $1}' "$t.time")" "$(awk '/peak memory footprint/{print $1}' "$t.time")" >> "$U/runs.tsv"
    grep -viE 'time|second|[0-9]+ ?ms|took|memory|MB' "$t.out" > "$t.masked"
  done
done
cat "$U/runs.tsv"
for f in "$U"/new.*.masked; do cmp -s "$f" "$U/old.1.masked" && echo "$(basename "$f"): same replies" || echo "$(basename "$f"): DIFFERENT replies"; done
rm -rf "$LOCK"; trap - EXIT
echo "lock released, done $(date +%T)"
