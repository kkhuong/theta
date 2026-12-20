#!/bin/bash
# Preflop performance benchmarks of stream W30 "pre-perf" (results/pre_perf_2026-12-15/README.md).
#
# usage: bench.sh OUT_DIR ROUNDS LABEL=BIN_DIR [LABEL=BIN_DIR ...] [-- BENCH ...]
#
# Each BIN_DIR holds `theta` and `fgs_bench` (release builds). Every benchmark runs in a fresh
# process under /usr/bin/time -l, the binaries interleaved (A B A B ...) so machine load hits
# them alike. One line per run goes to OUT_DIR/runs.tsv:
#   label bench round wall_s user_s sys_s max_rss_bytes peak_footprint_bytes
# and the program's output to OUT_DIR/<label>/<bench>.<round>.out (for the answer checks).
# Summarise with: snake summarize.py OUT_DIR/runs.tsv
#
# Settings (also in README.md): blinds 1000/2000 (fgs_bench) or 50/100 (theta call), BB ante
# 1bb posted first from the stack (`bb-ante-first`), no other ante. THETA_CACHE=off (no solve
# cache), THETA_TUNE=off (built-in speed defaults: every core), a fresh THETA_PLAY_DIR per run.
set -u
out=$1; rounds=$2; shift 2
bins=()
while [ $# -gt 0 ] && [ "$1" != "--" ]; do bins+=("$1"); shift; done
[ "${1:-}" = "--" ] && shift
all="tables fgs_ft6_1 fgs_ft9_1 fgs_ft8nl_1 fgs_ft6ko_1 fgs_ft6_2 fgs_ft6ko_2 fgs_ft8nl_2 fgs_ft9_2 fgs_ft6_3 fgs_ft6ko_3 mtt150 mtt1000 nash6 mc6 play100"
benches=${*:-$all}
mkdir -p "$out"
export THETA_CACHE=off THETA_TUNE=off
unset THETA_COMPAT THETA_FGS THETA_ICM THETA_ENDS THETA_THREADS

nash6='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","all-in"]},"iterations":300,"nodes":{"depth":1}}'
mc6='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","3x","all-in"]},"engine":"monte_carlo","iterations":20000000,"nodes":{"depth":1}}'
play100='{"stack_bb":100,"ante":"live","seed":1,"stateless":true,"first_button":"theta"}'

run() { # label bindir bench round
  local label=$1 bin=$2 b=$3 r=$4 o="$out/$1/$3.$4.out" t="$out/$1/$3.$4.time"
  mkdir -p "$out/$label"
  local cmd
  case $b in
    tables) cmd=("$bin/fgs_bench" tables) ;;
    fgs_*) local s=${b#fgs_}; cmd=("$bin/fgs_bench" "${s%_*}" "${s##*_}" 1) ;;
    mtt*) cmd=("$bin/fgs_bench" "$b" 0 1) ;;
    nash6) cmd=("$bin/theta" --json call nash "$nash6") ;;
    mc6) cmd=("$bin/theta" --json call nash "$mc6") ;;
    play100) local d; d=$(mktemp -d); export THETA_PLAY_DIR=$d; cmd=("$bin/theta" --json call play_new "$play100") ;;
  esac
  /usr/bin/time -l "${cmd[@]}" > "$o" 2> "$t"
  [ "$b" = play100 ] && rm -rf "$THETA_PLAY_DIR"
  awk -v l="$label" -v b="$b" -v r="$r" '
    / real / {w=$1; u=$3; s=$5}
    /maximum resident set size/ {m=$1}
    /peak memory footprint/ {p=$1}
    END {printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", l, b, r, w, u, s, m, p}' "$t" >> "$out/runs.tsv"
  tail -1 "$out/runs.tsv"
}

for r in $(seq 1 "$rounds"); do
  for b in $benches; do
    # Rotate which binary goes first each round.
    n=${#bins[@]}
    for k in $(seq 0 $((n - 1))); do
      spec=${bins[$(((k + r) % n))]}
      run "${spec%%=*}" "${spec#*=}" "$b" "$r"
    done
  done
done
