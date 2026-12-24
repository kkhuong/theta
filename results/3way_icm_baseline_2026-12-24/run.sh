#!/bin/bash
# The measurements of README.md: every spot solved with suits reduced by the engine before (a checkout of main at
# cc7a4871 with this branch's two test files copied in) and after, each answer measured on the full tree.
#   run.sh BEFORE_BIN AFTER_BIN > raw/true_gain.txt
# The programs: `cargo test --release -p theta-api --test multiway_iso_true_gain --no-run` in each checkout.
# One thread a solve, one solve a core. Columns: engine | board | stacks | model | storage | iterations | gain reported |
# true gain (both % of the pot's worth) | largest gap between suit twins' strategies, every hand | hands reached 5 % |
set -u
before=$1 after=$2
jobs() {
  for bits in 32 16; do
    for m in ICM satellite bounty FGS MTT_ICM chip_EV; do echo "BOARD=Ks8s4d7d STACKS=50,35,60 MODEL=$m BITS=$bits AT=300,1000"; done
  done
  for m in ICM chip_EV; do
    for s in 9s6s5d2d:12,15,10 AsTs6d3d:100,90,110 Js8s4s7d:20,30,25 8s6s5s2s:12,15,10 Ks8s4s7s:100,90,110 KsKh4d7c:12,100,45 7s7h7d2c:20,30,25; do
      echo "BOARD=${s%:*} STACKS=${s#*:} MODEL=$m BITS=16 AT=300,1000"
    done
    for s in Ks8s4d:50,35,60 9s7s5s:12,15,10 QsQh3d:20,30,25 8s8h8d:12,100,45 As9s4s:100,90,110; do
      echo "BOARD=${s%:*} STACKS=${s#*:} MODEL=$m BITS=16 AT=100,300"
    done
  done
}
jobs | while read -r j; do echo "$j W=before X=$before"; echo "$j W=after X=$after"; done |
  xargs -P "$(nproc)" -I{} sh -c 'export {}; RAYON_NUM_THREADS=1 "$X" --ignored --nocapture --exact measure | grep "^|" | cut -d"|" -f1-10 | sed "s/^/| $W /; s/$/|/"'
