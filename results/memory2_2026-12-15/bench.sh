#!/bin/bash
# Stream W29 "pf-perf" benchmark (results/pf_perf_2026-12-15/README.md), reused by W31 "layout" (results/layout_2026-12-15)
# and W33 "memory2" (results/memory2_2026-12-15: raw lines go to raw/ here).
#
#   results/pf_perf_2026-12-15/bench.sh BIN_DIR LABEL CASE [REPS]
#
# BIN_DIR holds `pf_perf`, `pf_perf_play` (examples of theta-postflop / theta-api) and `theta`
# (theta-cli), all release builds:
#   cargo build --release -p theta-postflop --example pf_perf
#   cargo build --release -p theta-api --example pf_perf_play
#   cargo build --release -p theta-cli
# CASE: k72r (theta-check flop_srp20), turn (turn_srp), river (river_srp), river2k (river_srp,
# exactly 2000 iterations), report (postflop_report,
# 13 "quick" flops), save (turn_srp after 100 iterations: .theta save + load), play_turn, play_river
# (Play's exact street re-solve). Every repeat is a fresh process under /usr/bin/time -l; the raw
# lines (the program's JSON, then wall / user / sys seconds and peak RSS bytes) go to
# raw/LABEL_CASE.txt. All 11 threads (rayon default). No ante anywhere (postflop trees: the pot is
# dead money at the root). Take the benchmark lock first (mkdir /Users/kkhuong/Code/.bench_lock).
set -euo pipefail
BIN=$1 LABEL=$2 CASE=$3 REPS=${4:-3}
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$HERE/raw/${LABEL}_${CASE}.txt
TMP=${TMPDIR:-/tmp}/pf_perf_$$
mkdir -p "$TMP" "$HERE/raw"
export THETA_CACHE=off THETA_TUNE=off
BB_DEF="99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o"
BTN_OPEN="22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"
case $CASE in
  k72r) CMD=("$BIN/pf_perf" flop_srp20 "$TMP/fp.txt") ;;
  turn) CMD=("$BIN/pf_perf" turn_srp "$TMP/fp.txt") ;;
  river) CMD=("$BIN/pf_perf" river_srp "$TMP/fp.txt") ;;
  # The river solve takes ~6 ms: a fixed 2000 iterations make its time measurable.
  river2k) export PF_PERF_ITERS=2000; CMD=("$BIN/pf_perf" river_srp) ;;
  save) CMD=("$BIN/pf_perf" save turn_srp "$TMP/save.theta") ;;
  play_turn) CMD=("$BIN/pf_perf_play" turn) ;;
  play_river) CMD=("$BIN/pf_perf_play" river) ;;
  report)
    # 100bb single-raised pot (BTN open 2.5bb, BB call): pot 6, 97 behind; report defaults
    # (accuracy 1.5 % pot, at most 300 iterations, flop 33/75 %, turn and river 75 %, no raises).
    printf '{"spot":{"pot":6,"stack":97,"oop_range":"%s","ip_range":"%s"},"flops":"quick"}' "$BB_DEF" "$BTN_OPEN" > "$TMP/report.json"
    CMD=("$BIN/theta" --json call postflop_report "@$TMP/report.json") ;;
  *) echo "unknown case $CASE" >&2; exit 2 ;;
esac
for r in $(seq 1 "$REPS"); do
  /usr/bin/time -l "${CMD[@]}" > "$TMP/out.txt" 2> "$TMP/time.txt"
  if [ "$CASE" = report ]; then
    # The report is large: keep its overall numbers only.
    snake -c 'import json,sys; d=json.load(open(sys.argv[1])); d=d.get("result",d); print(json.dumps({"flops":len(d.get("flops",d.get("rows",[]))),"overall":d.get("overall")}))' "$TMP/out.txt" > "$TMP/line.txt"
  else
    tail -1 "$TMP/out.txt" > "$TMP/line.txt"
  fi
  wall=$(awk '/real/ {print $1}' "$TMP/time.txt")
  user=$(awk '/real/ {print $3}' "$TMP/time.txt")
  sys=$(awk '/real/ {print $5}' "$TMP/time.txt")
  rss=$(awk '/maximum resident set size/ {print $1}' "$TMP/time.txt")
  echo "$(cat "$TMP/line.txt") wall=$wall user=$user sys=$sys rss=$rss" | tee -a "$OUT"
  if [ -f "$TMP/fp.txt" ]; then cp "$TMP/fp.txt" "$HERE/raw/${LABEL}_${CASE}.fingerprint"; fi
done
rm -rf "$TMP"
