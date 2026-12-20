#!/bin/bash
# A/B of the heads-up 16-bit (compressed) solves, which scripts/bench.sh does not run: pf_perf with
# PF_PERF_COMPRESS=1 (Game::with_options(.., BuildOptions { compressed: true, isomorphic: true })) on turn_srp and
# flop_srp20 (K72r, theta-check's spot: pot 1000, stack 3500, no ante), old and new build alternately, under the
# shared benchmark lock (taken by the caller: run it inside `scripts/bench.sh`'s lock or hold the lock yourself).
#
#   compressed_ab.sh OLD_BIN_DIR NEW_BIN_DIR OUT_DIR [turn_reps] [flop_reps]
#
# One line per process in OUT_DIR/runs.tsv: build, case, rep, wall s, CPU s, peak RSS, peak footprint, fingerprint.
set -u
OLD=$1 NEW=$2 OUT=$3 TURN_REPS=${4:-3} FLOP_REPS=${5:-1}
mkdir -p "$OUT"
export THETA_CACHE=off THETA_TUNE=off PF_PERF_COMPRESS=1
printf 'build\tcase\trep\twall_s\tcpu_s\trss_bytes\tfootprint_bytes\tfingerprint\n' > "$OUT/runs.tsv"
for spot in turn_srp flop_srp20; do
  reps=$TURN_REPS; [ $spot = flop_srp20 ] && reps=$FLOP_REPS
  for rep in $(seq 1 "$reps"); do
    for who in old new; do
      bin=$OLD; [ $who = new ] && bin=$NEW
      t="$OUT/$who.$spot.$rep"
      /usr/bin/time -l "$bin/pf_perf" "$spot" "$t.fp" > "$t.out" 2> "$t.time"
      wall=$(awk '/ real /{print $1}' "$t.time")
      cpu=$(awk '/ real /{print $3 + $5}' "$t.time")
      rss=$(awk '/maximum resident set size/{print $1}' "$t.time")
      fp=$(awk '/peak memory footprint/{print $1}' "$t.time")
      sum=$(shasum -a 256 "$t.fp" | cut -c1-16)
      printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$who" "$spot" "$rep" "$wall" "$cpu" "$rss" "$fp" "$sum" >> "$OUT/runs.tsv"
    done
  done
done
cat "$OUT/runs.tsv"
