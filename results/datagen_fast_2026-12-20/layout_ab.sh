#!/bin/bash
# Thread layout A/B for leafnet_data (README "Thread layout"): the same 12 ICM spots (n 2,000,000-2,000,011) made by
# A = one process x 6 threads and B = 6 processes x 1 thread, alternating A B A B, each under nice -n 20. Both use 6
# threads, so on a shared machine they get about the same share of it. Prints wall, CPU (user + sys) and spots per
# hour per run; the labels must be identical between layouts (checked at the end).
#   BIN=<release examples> bash layout_ab.sh OUT_DIR [ROUNDS]
set -u
O=$1; R=${2:-2}; mkdir -p $O
run() { # TAG WORKERS THREADS
  local d=$O/$1; rm -rf $d; mkdir -p $d
  local t0=$(date +%s.%N 2>/dev/null || date +%s)
  /usr/bin/time -p bash -c "for w in \$(seq 0 $(( $2 - 1 ))); do THETA_THREADS=$3 LEAFNET_ICM=1 LEAFNET_OFFSET=2000000 LEAFNET_WORKER=\$w LEAFNET_WORKERS=$2 nice -n 20 $BIN/leafnet_data $d/w\$w.jsonl $(( 12 / $2 )) 2> $d/w\$w.log & done; wait" 2> $d/time.txt
  echo "$1: $(cat $d/w*.jsonl | wc -l) spots; $(tr '\n' ' ' < $d/time.txt); load $(sysctl -n vm.loadavg)"
}
for r in $(seq 1 $R); do
  run A$r 1 6
  run B$r 6 1
done
snake - "$O" <<'PY'
import json, sys, glob, os
o = sys.argv[1]
lab = {}
for d in sorted(glob.glob(os.path.join(o, "*"))):
    for f in glob.glob(os.path.join(d, "w*.jsonl")):
        for l in open(f):
            x = json.loads(l); lab.setdefault(x["n"], []).append((os.path.basename(d), json.dumps(x["delta"])))
same = all(len(set(v for _, v in vs)) == 1 for vs in lab.values())
print(f"{len(lab)} spot numbers, labels identical across every run and layout: {same}")
PY
