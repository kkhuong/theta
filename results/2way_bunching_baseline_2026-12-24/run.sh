#!/bin/bash
# run.sh BIN > raw/after.txt   (BIN: the test program bunching_baseline_2way; one thread a solve, one solve a core)
# Columns: board | OOP's stack x IP's over it | model | method, folded | storage | whole equities: gain reported | true | EVs off by |
# counted from losing the pot: the same three | the two solves' EVs apart | equity over the pot's worth. In % of the pot's worth.
BIN=$1
jobs() {
  for s in "Ks8s4d7d 50 1.2" "9s6s5d2d 12 1.2" "AsTs6d3d 100 1.2" "Js8s4s7d 25 0.4" "8s6s5s2s 12 3" "Ks8s4s7s 100 0.5" "KsKh4d7c 50 1.2" "7s7h7d2c 25 3" "Qh9c5d2s 25 1.2" "Kd7c3h9s2d 50 1.2"; do
    set -- $s
    for m in ${METHODS:-separable exact}; do echo "BOARD=$1 STACK=$2 COVER=$3 METHOD=$m AT=600"; done
  done
  for s in "Ks8h4d 50 1.2" "9s7s5d 12 1.2" "As9s4s 100 0.5" "QsQh3d 25 3" "8s8h8d 25 1.2"; do
    set -- $s
    for m in ${METHODS:-separable exact}; do echo "BOARD=$1 STACK=$2 COVER=$3 METHOD=$m AT=200"; done
  done
  for m in ${METHODS:-separable exact}; do
    for e in satellite bounty; do echo "METHOD=$m MODEL=$e AT=600"; echo "BOARD=Qh9c5d2s STACK=100 COVER=0.5 METHOD=$m MODEL=$e AT=600"; done
    for x in "BITS=16" "LAST=1" "FOLDED=4" "FOLDED=3"; do echo "METHOD=$m $x AT=600"; done
  done
}
jobs | xargs -P 4 -I{} sh -c "env RAYON_NUM_THREADS=1 {} $BIN --ignored --nocapture --exact measure 2>&1 | grep -E '^\||panicked'"
