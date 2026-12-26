#!/bin/bash
# time.sh BEFORE_BIN AFTER_BIN > raw/times.txt: in turn on a quiet machine, 4 threads, 60 iterations; the last column is ms per iteration (iterating only).
N=$2
B=$1
set -u
for r in 1 2 3 4 5; do for m in ICM chip_EV; do for b in 16 32; do for w in before after; do
  [ $w = before ] && X=$B || X=$N
  BOARD=${BOARD:-Ks8s4d7d} MODEL=$m BITS=$b AT=60 $X --ignored --nocapture --exact measure | grep '^|' | sed "s/^/| $w $r /"
done; done; done; done
