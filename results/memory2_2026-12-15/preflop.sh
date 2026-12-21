#!/bin/bash
# Stream W33 "memory2": the preflop tables mapped from theta's table cache and shared between
# processes (results/memory2_2026-12-15/README.md). Take the benchmark lock first (quiet.sh).
#
#   results/memory2_2026-12-15/preflop.sh BASE_BIN NEW_BIN [ROUNDS]
#
# BASE_BIN / NEW_BIN hold `fgs_bench` (theta-core example) and `theta` (theta-cli), release builds.
# Every run is a fresh process under /usr/bin/time -l; one line per process in raw/preflop.txt:
#   case label round wall_s cpu_s max_rss_bytes peak_footprint_bytes [program output]
# Labels: base (origin/main 6a88692: tables decoded into the heap), heap (this branch,
# THETA_TABLE_CACHE=off), cold (this branch, an empty cache directory: the first run builds the
# files), warm (this branch, the files present: mapped).
# Cases:
#   tables      `fgs_bench tables`: load the two-way, three-way and FGS range tables (load time)
#   conc_fgs    4 x `fgs_bench ft9 2 1` at once (FGS depth 2, 9 players; 2 threads each)
#   conc_nash6  4 x `theta call nash` enumerated 6-max 25bb at once (2 threads each)
# Settings: FGS ft9 = blinds 1000/2000, BB ante 1bb posted first from the stack (bb-ante-first),
# stacks 18/11.5/25/14/9.5/21/16.5/12/23 bb, payouts 50/32/22/16/12.5/10/8/6.5/5 (pre_perf's);
# nash6 = 6-max, 25bb (2500 chips, BB 100, SB 50), BB ante 1bb (bb_ante_first, from the stack),
# tree 2.2bb open / all-in, 300 iterations, chip EV. THETA_CACHE=off (no solve cache),
# THETA_TUNE=off. THETA_COMPAT unset (theta's own numbers).
set -u
BASE=$1 NEW=$2 ROUNDS=${3:-3}
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$HERE/raw/preflop.txt
TMP=${TMPDIR:-/tmp}/w33_pre_$$
mkdir -p "$TMP" "$HERE/raw"
export THETA_CACHE=off THETA_TUNE=off
unset THETA_COMPAT THETA_FGS THETA_ICM THETA_ENDS THETA_THREADS THETA_TABLE_CACHE THETA_TABLE_CACHE_DIR
WARM=$TMP/warm
nash6='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","all-in"]},"iterations":300,"nodes":{"depth":1}}'

# one CASE LABEL ROUND TAG CMD...: a process under time -l, its line appended to OUT.
one() {
  local c=$1 l=$2 r=$3 tag=$4; shift 4
  /usr/bin/time -l "$@" > "$TMP/$tag.out" 2> "$TMP/$tag.time"
  awk -v c="$c" -v l="$l" -v r="$r" -v o="$(tail -c 200 "$TMP/$tag.out" | tr '\n' ' ' | cut -c1-160)" '
    / real / {w=$1; u=$3 + $5}
    /maximum resident set size/ {m=$1}
    /peak memory footprint/ {p=$1}
    END {printf "%s %s %s %s %.2f %s %s %s\n", c, l, r, w, u, m, p, o}' "$TMP/$tag.time" >> "$OUT"
  tail -1 "$OUT"
}

# env for a label
envs() {
  case $1 in
    base) echo "" ;;
    heap) echo "THETA_TABLE_CACHE=off" ;;
    cold) rm -rf "$TMP/cold"; echo "THETA_TABLE_CACHE_DIR=$TMP/cold" ;;
    warm) echo "THETA_TABLE_CACHE_DIR=$WARM" ;;
  esac
}
bin() { [ "$1" = base ] && echo "$BASE" || echo "$NEW"; }

# Fill the warm cache once (both FGS and the three-way table, theta's numbers).
THETA_TABLE_CACHE_DIR=$WARM "$NEW/fgs_bench" tables > /dev/null

for r in $(seq 1 "$ROUNDS"); do
  for l in base heap cold warm; do
    e=$(envs $l)
    one tables $l "$r" t env $e "$(bin $l)/fgs_bench" tables
  done
  for l in base heap warm; do
    for c in conc_fgs conc_nash6; do
      e=$(envs $l)
      for j in 1 2 3 4; do
        if [ $c = conc_fgs ]; then
          RAYON_NUM_THREADS=2 THETA_THREADS=2 env $e /usr/bin/time -l "$(bin $l)/fgs_bench" ft9 2 1 > "$TMP/$j.out" 2> "$TMP/$j.time" &
        else
          RAYON_NUM_THREADS=2 THETA_THREADS=2 env $e /usr/bin/time -l "$(bin $l)/theta" --json call nash "$nash6" > "$TMP/$j.out" 2> "$TMP/$j.time" &
        fi
      done
      wait
      for j in 1 2 3 4; do
        awk -v c="$c" -v l="$l" -v r="$r" -v j="$j" '
          / real / {w=$1; u=$3 + $5}
          /maximum resident set size/ {m=$1}
          /peak memory footprint/ {p=$1}
          END {printf "%s %s %s.%s %s %.2f %s %s\n", c, l, r, j, w, u, m, p}' "$TMP/$j.time" >> "$OUT"
        tail -1 "$OUT"
      done
      # answers (compared across labels afterwards: same checksums / JSON)
      for j in 1 2 3 4; do cp "$TMP/$j.out" "$HERE/raw/preflop_${c}_${l}_${r}.$j.out"; done
    done
  done
done
rm -rf "$TMP"
