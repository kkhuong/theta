#!/bin/bash
# Stream W33 "memory2": every measurement of results/memory2_2026-12-15/README.md, in four windows
# of the shared benchmark lock (quiet.sh takes it; this script releases it at the end).
#
#   results/memory2_2026-12-15/run.sh BASE_BIN NEW_BIN WINDOW
#
# BASE_BIN: origin/main 6a88692 (W31's arena layout); NEW_BIN: this branch. Each holds pf_perf,
# pf_mem, bench_iso, pf_perf_play, fgs_bench (examples) and theta (theta-cli), release builds.
# Windows: small (turn, river, river2k, save, play_turn, play_river, 4 x turn_srp at once, tree
# build, memory estimate), k72r, report, preflop. Base and new alternate run by run. No ante in any
# postflop case (the pot is dead money at the root); preflop settings in preflop.sh.
set -u
BASE=$1 NEW=$2 WIN=$3
HERE=$(cd "$(dirname "$0")" && pwd)
"$HERE/quiet.sh"
trap 'rmdir /Users/kkhuong/Code/.bench_lock' EXIT
export THETA_CACHE=off THETA_TUNE=off
case $WIN in
  small)
    for c in turn river river2k save play_turn play_river; do
      for r in 1 2 3; do
        "$HERE/bench.sh" "$BASE" base "$c" 1
        "$HERE/bench.sh" "$NEW" w33 "$c" 1
      done
    done
    for r in 1 2 3; do
      "$HERE/concurrent.sh" "$BASE" base 4 1
      "$HERE/concurrent.sh" "$NEW" w33 4 1
    done
    # Tree build alone (K72r tree, no solve): build time and peak RSS.
    for r in 1 2 3; do
      for l in base w33; do
        b=$BASE; [ $l = w33 ] && b=$NEW
        /usr/bin/time -l "$b/pf_mem" flop_srp20 > "$HERE/raw/${l}_treebuild.$r.out" 2> "$HERE/raw/${l}_treebuild.$r.time"
        echo "$l treebuild $(awk '/ real /{w=$1; u=$3+$5} /maximum resident/{m=$1} /peak memory footprint/{p=$1} END{print "wall="w" cpu="u" rss="m" footprint="p}' "$HERE/raw/${l}_treebuild.$r.time")" | tee -a "$HERE/raw/treebuild.txt"
      done
    done
    # Memory estimate check (estimate.rs): Kh7d2c, 75 % + all-in, full tree, 20 iterations.
    for l in base w33; do
      b=$BASE; [ $l = w33 ] && b=$NEW
      for mode in "" compressed; do
        /usr/bin/time -l "$b/bench_iso" Kh7d2c full $mode 20 > "$HERE/raw/est.out" 2> "$HERE/raw/est.time"
        echo "$l $(cat "$HERE/raw/est.out") rss=$(awk '/maximum resident/{print $1}' "$HERE/raw/est.time")" | tee -a "$HERE/raw/estimate.txt"
      done
    done
    rm -f "$HERE/raw/est.out" "$HERE/raw/est.time"
    ;;
  k72r)
    for r in 1 2 3; do
      "$HERE/bench.sh" "$BASE" base k72r 1
      "$HERE/bench.sh" "$NEW" w33 k72r 1
    done
    ;;
  report)
    for r in 1 2 3; do
      "$HERE/bench.sh" "$BASE" base report 1
      "$HERE/bench.sh" "$NEW" w33 report 1
    done
    ;;
  preflop)
    "$HERE/preflop.sh" "$BASE" "$NEW" 3
    ;;
esac
