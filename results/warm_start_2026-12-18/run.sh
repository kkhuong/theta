#!/bin/bash
# Cold against warm-started postflop_solve (README): every spot of spots.sn, REPS repeats, the two modes alternating
# (which goes first alternates), each a fresh `theta --json call postflop_solve` under /usr/bin/time -l, with a
# no-swap watchdog (killed when swap grows by 1 GB or free + inactive memory falls under 10 %). The warm side needs
# postflop_solve's `warm_start`, which is not merged: build theta with postflop_solve_warm_start.patch applied.
#   BENCH_ANYTIME=1 scripts/bench.sh lock --quiet -- results/warm_start_2026-12-18/run.sh THETA_BIN OUT [REPS] [SPOTS]
# Writes OUT/runs.tsv (one line per process) and OUT/raw/SPOT.MODE.REP.json (the result without the root's hands).
set -u
BIN=$1; OUT=$2; REPS=${3:-3}; ONLY=${4:-}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT/raw"
snake "$HERE/spots.sn" "$OUT" > /dev/null
export THETA_CACHE=off THETA_TUNE=off
unset THETA_THREADS THETA_MEMORY_MB THETA_DEVICE
swap() { sysctl -n vm.swapusage | sed -E 's/.*used = ([0-9.]+)M.*/\1/' | cut -d. -f1; }
avail_pct() { vm_stat | awk '/Pages free|Pages inactive|Pages speculative/ {gsub("\\.","",$NF); s+=$NF} END {printf "%d", s*16384*100/(18*1024*1024*1024)}'; }
[ -f "$OUT/runs.tsv" ] || printf 'spot\tmode\trep\twall_s\tpeak_rss_mb\titerations\tclock\texploitability_pct\tfine_ms\tcoarse_iterations\tcoarse_ms\tmap_ms\tcoarse_storage\tstorage\tswap_mb\n' > "$OUT/runs.tsv"
one() { # spot mode rep
  local req="$OUT/requests/$1.json" res="$OUT/raw/$1.$2.$3.json" tm="$OUT/raw/$1.$2.$3.time"
  [ "$2" = warm ] && req="$OUT/requests/$1.warm.json"
  local base; base=$(swap)
  /usr/bin/time -l "$BIN" --json call postflop_solve "$(cat "$req")" > "$res.full" 2> "$tm" &
  local pid=$!
  while kill -0 $pid 2>/dev/null; do
    if [ $(( $(swap) - base )) -gt 1024 ] || [ "$(avail_pct)" -lt 10 ]; then
      echo "WATCHDOG: $1 $2 $3 stopped (swap $base -> $(swap) MB, available $(avail_pct) %)" | tee -a "$OUT/watchdog.log"
      pkill -P $pid; kill $pid; wait $pid; return 1
    fi
    sleep 1
  done
  wait $pid
  snake - "$res.full" "$res" "$tm" "$1" "$2" "$3" "$(swap)" >> "$OUT/runs.tsv" <<'PY'
import json, re, sys
full, res, tm, spot, mode, rep, swap = sys.argv[1:]
d = json.load(open(full))
d.pop("root", None)
json.dump(d, open(res, "w"))
t = open(tm).read()
wall = float(re.search(r"([\d.]+) real", t).group(1))
rss = int(re.search(r"(\d+)\s+maximum resident set size", t).group(1)) / 1e6
r = d["run"]; w = r.get("warm_start") or {}; c = w.get("coarse") or {}
pct = d["exploitability"] / d["pot"] * 100
print("\t".join(str(x) for x in [spot, mode, rep, wall, round(rss), r["iterations"], r["total_iterations"], round(pct, 4), r["elapsed_ms"],
      c.get("iterations", ""), c.get("elapsed_ms", ""), w.get("map_ms", ""), c.get("storage", ""), r["estimate"].get("storage", ""), swap]))
PY
  rm -f "$res.full"
}
for spot in $(cd "$OUT/requests" && ls *.json | grep -v warm | sed 's/.json$//'); do
  [ -n "$ONLY" ] && ! echo ",$ONLY," | grep -q ",$spot," && continue
  for rep in $(seq 1 "$REPS"); do
    if [ $((rep % 2)) = 1 ]; then order="cold warm"; else order="warm cold"; fi
    for mode in $order; do
      one "$spot" "$mode" "$rep" || exit 9
      tail -1 "$OUT/runs.tsv"
    done
  done
done
