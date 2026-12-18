#!/bin/bash
# PGO training run (speed pass 2026-12-17, item 4): the instrumented programs of BIN_DIR on workloads like the
# benchmark suite's but not the same spots or sizes (so the A/B is not measured on its own training data).
#   train.sh INSTRUMENTED_BIN_DIR PROFILE_DIR
set -u
B=$1; P=$2; mkdir -p "$P"; export LLVM_PROFILE_FILE="$P/%p-%m.profraw" THETA_CACHE=off THETA_TUNE=off
W=$(mktemp -d)
BB="99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o"
BTN="22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"
# postflop: other spots than the suite's (flop_small, river_polar, a 16-bit turn)
"$B/pf_perf" flop_small > /dev/null
"$B/pf_perf" river_polar > /dev/null
PF_PERF_COMPRESS=1 PF_PERF_ITERS=150 "$B/pf_perf" turn_srp > /dev/null
"$B/pf_mem" turn_srp > /dev/null
"$B/theta" --json call postflop_solve "{\"board\":\"Qs8s3d\",\"pot\":100,\"stack\":300,\"oop_range\":\"$BB\",\"ip_range\":\"$BTN\",\"bets\":{\"flop\":{\"bet\":\"50\"},\"turn\":{\"bet\":\"66\"},\"river\":{\"bet\":\"75\"}},\"accuracy\":1}" > /dev/null
"$B/pf_perf_play" turn > /dev/null 2>&1
# preflop: FGS (fgs_bench has only the suite's four tables, so these are suite spots too), MTT against 400 others,
# enumerated and Monte Carlo with other stacks and sizes
"$B/fgs_bench" ft6 2 1 > /dev/null
"$B/fgs_bench" ft8nl 1 1 > /dev/null
"$B/fgs_bench" ft6ko 2 1 > /dev/null
"$B/fgs_bench" mtt400 0 1 > /dev/null
"$B/theta" --json call nash '{"stacks":[3000,2000,2600,1800,2400,2200],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2bb","all-in"]},"iterations":200,"nodes":{"depth":1}}' > /dev/null
"$B/theta" --json call nash '{"stacks":[2000,2000,2000,2000,2000,2000],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.5bb","3x","all-in"]},"engine":"monte_carlo","iterations":5000000,"nodes":{"depth":1}}' > /dev/null
mkdir -p "$W/play"; THETA_PLAY_DIR="$W/play" "$B/theta" --json call play_new '{"stack_bb":50,"seed":3,"stateless":true,"first_button":"theta"}' > /dev/null
rm -rf "$W"
ls "$P" | wc -l
