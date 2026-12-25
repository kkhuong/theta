#!/bin/bash
# theta's one benchmark entry point (refactor phase 0, docs/REFACTOR_2026-12.md). It wraps the tooling of
# results/{pf_perf,pre_perf,layout,memory2}_2026-12-15 so every phase measures the same cases the same way.
#
#   scripts/bench.sh list
#   scripts/bench.sh run BIN_DIR OUT_DIR [--reps 3] [--only a,b] [--skip a,b] [--skip-long]
#   scripts/bench.sh compare [--tol] [--warn-perf] BASELINE_DIR NEW_DIR
#   scripts/bench.sh ab BASE_BIN_DIR NEW_BIN_DIR OUT_DIR [run options]
#   scripts/bench.sh lock [--quiet] [--] CMD [ARGS]   run CMD holding the lock (a build, then `bench.sh run` inside
#                                              it); --quiet: wait for a quiet machine before CMD (CMD measures itself)
#   scripts/bench.sh wait                      return once no timing run holds the lock (what builds call first)
#
# Night window (the owner 2026-12-17): timings (`run`, `ab`, `lock --quiet`) run only between 22:00 and 08:00
# (BENCH_WINDOW=22-8, local time) and refuse outside it with exit 4, unless BENCH_ANYTIME=1. Inside the window any
# holder of the lock makes builds wait (`bench.sh wait`: scripts/integrate.sh, scripts/test-affected.sh,
# scripts/slot.sh run); by day only a timing run (BENCH_ANYTIME) does, and plain `bench.sh lock` builds run freely
# side by side. A timing run marks the lock with a `timing` file.
# Builds never wait behind a lock that only waits (the owner 2026-12-20: a quiet-timing run held the lock for 30+ minutes
# while waiting for quiet, blocking every build, which kept the machine busy): while a holder waits for a quiet
# machine the lock carries a `quiet_wait` file and `bench.sh wait` returns at once. The quiet wait is capped
# (BENCH_QUIET_MAX, default 1800 s): past it the timing runs anyway and is marked noisy (`noisy: ...` in meta.txt,
# BENCH_NOISY=1 exported to CMD); BENCH_QUIET_STRICT=1 gives up with exit 3 instead. And no hold starves the builds:
# `bench.sh wait` stops waiting once the current timing has held the lock for BENCH_HOLD_MAX seconds (default 2700,
# 45 minutes, counted from the quiet start, the lock's `since` file); the timing goes on, beside the builds.
#
# BIN_DIR holds release builds of `theta` (theta-cli) and the examples `pf_perf`, `pf_mem` (theta-postflop),
# `pf_perf_play` (theta-play), `fgs_bench` (theta-preflop); a cargo `target/release` directory works too (the
# examples are then found in its examples/ folder). Build them with:
#   cargo build --release -p theta-postflop -p theta-play -p theta-preflop -p theta-cli \
#       --example pf_perf --example pf_mem --example pf_perf_play --example fgs_bench --bin theta
#
# run: first takes the shared benchmark lock (mkdir ~/Code/.bench_lock, or $BENCH_LOCK; an owner file
# inside; released on exit only if it is ours; a lock whose bench.sh owner died is removed), then, holding it, waits
# for a quiet machine (no rustc / cargo, 1-minute load under 3; BENCH_QUIET_MAX=SECONDS gives up with exit 3,
# BENCH_NO_WAIT=1 skips the wait; past BENCH_QUIET_MAX, default 1800 s, it times anyway, marked noisy). Lock first, so two runners cannot both see a quiet machine and start together. Every repeat is a fresh process under /usr/bin/time -l: wall, CPU (user + sys), peak RSS, peak
# footprint and a fingerprint of the answer. Writes OUT_DIR/runs.tsv (every process), OUT_DIR/summary.tsv and
# OUT_DIR/summary.md (medians of the repeats; "stable" = the same fingerprint in every repeat), OUT_DIR/meta.txt
# and the first repeat's outputs in OUT_DIR/raw/. The phase-0 baseline is results/refactor_baseline_2026-12-16/.
#
# compare: per case, flags median wall time more than 3 % above the baseline, median peak RSS more than 2 %
# above it, a changed answer (mc6, multi-threaded Monte Carlo, excepted) and cases missing on either side;
# exit 1 when anything is flagged (--warn-perf: time and memory only warn, printed WARN-TIME / WARN-MEMORY, and never
# set the exit status; answers, missing cases and unstable repeats still do). Two modes for the answers:
#   exact (default): any fingerprint change is flagged. For refactor moves, which keep the same bits.
#   --tol: the first repeat's outputs in each side's raw/ are compared number by number within the bars of
#     docs/ARCHITECTURE.md principle 8 (preflop EVs 1e-9 relative, strategies 1e-6, range texts one unit of
#     their last printed digit, FGS end equities 5e-5, DE-ICM / MTT end equities 1e-12 of the prize pool,
#     postflop exploitability no worse and strategies / hand EVs within 1e-3); each case prints its largest
#     error per kind. For speed changes that may move the last bits. Cases without raw outputs fall back to
#     the fingerprints.
#
# ab: base and new builds alternating in one window under one lock: for each case and repeat, one process of
# each (which goes first alternates), so load hits both alike. Writes OUT_DIR/base and OUT_DIR/new (each as
# `run` writes it) and prints `compare --tol OUT_DIR/base OUT_DIR/new`.
#
# Settings: THETA_CACHE=off (no solve cache), THETA_TUNE=off (built-in speed defaults: every core);
# THETA_X86_LEVEL=baseline (each program runs itself, not the x86-64-v3 copy beside it); THETA_COMPAT, THETA_FGS,
# THETA_ICM, THETA_ENDS, THETA_THREADS unset (theta's own numbers). The preflop cases other than tables_cold use one
# table cache directory filled before they run (OUT_DIR/raw/warm: mapped tables, as a user's second run). Ante
# structure: postflop cases have NO ante (the pot is dead money at the root); preflop cases post a BB ante of 1bb
# first, from the stack (bb_ante_first / BigBlindAnteFirst), no other ante; play_turn / play_river / play100 use
# Play's structures (play_* no ante, blinds 100/200; play100 `live`: 1bb BB ante before the blind, from the stack).
#
# Cases (`scripts/bench.sh list`), fingerprints:
#   k72r, turn, river, river2k, conc_turn4: sha256 of pf_perf's fingerprint file (exploitability, EVs, root
#     strategy, every hand's EV, to 9 digits)
#   treebuild: sha256 of pf_mem's output (node counts and bytes)
#   save, play_turn, play_river: sha256 of the program's JSON line without timing fields (*_s)
#   report: sha256 of the report's flop count and overall numbers
#   tables_cold, tables_warm, fgs_*, mtt*, conc_fgs4: fgs_bench's checksum of the tables / end equities (fgs_*
#     and mtt* also keep every end equity in raw/CASE.1.dump, FGS_BENCH_DUMP, for compare --tol)
#   nash6, mc6, mc6_det, play100, conc_nash6_4: sha256 of theta's JSON output without timing / session / thread
#     fields (bench_util.py SKIP); mc6 (multi-threaded Monte Carlo) is recorded but not compared (not repeatable
#     across runs); mc6_det is its repeatable twin (one thread, fixed seed) and is compared
#   concurrent cases: every process of a round must print the same fingerprint (else MISMATCH)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
UTIL="$HERE/bench_util.py"
# The lock is shared by every checkout on the owner's Mac; elsewhere (an x86_64 machine for scripts/x86-ab.sh) it is
# the user's own.
if [ -d "$HOME/Code" ]; then LOCK=${BENCH_LOCK:-$HOME/Code/.bench_lock}; else LOCK=${BENCH_LOCK:-$HOME/.theta_bench_lock}; fi
# Portable to Linux and to Windows' Git Bash (2026-12-18, cross-platform phase 1): Python is `snake` on the owner's Mac,
# else python3 / python; the timing is BSD `/usr/bin/time -l` (macOS), GNU `/usr/bin/time -v` (Linux), else bash's
# `time` (Git Bash: wall and CPU, no memory); the load average from sysctl or /proc/loadavg.
# The first Python that runs: Windows puts a `python3` on the PATH that only opens the Store.
# (Not inside ${..:-$(..)}: macOS's bash 3.2 does not parse a loop there.)
PY=${BENCH_PYTHON:-}
if [ -z "$PY" ]; then for p in snake python3 python; do if "$p" -c '' 2> /dev/null; then PY=$p; break; fi; done; fi
snake() { "$PY" "$@"; }
if /usr/bin/time -l true > /dev/null 2>&1; then TIME_KIND=bsd
elif /usr/bin/time -v true > /dev/null 2>&1; then TIME_KIND=gnu
else TIME_KIND=bash; fi
# The 1-, 5- and 15-minute load averages, "a b c".
loadavg() {
  if [ -r /proc/loadavg ]; then cut -d' ' -f1-3 /proc/loadavg
  else sysctl -n vm.loadavg 2>/dev/null | tr -d '{}' | awk '{print $1, $2, $3}'; fi
}
load1() { loadavg | awk '{print $1}'; }
running() { pgrep "$@" > /dev/null 2>&1; }
# An absolute path the programs can open: Git Bash's /d/... becomes D:/... for native Windows programs.
apath() { local p; p=$(cd "$1" && pwd) || return 1; if command -v cygpath > /dev/null 2>&1; then cygpath -m "$p"; else printf '%s\n' "$p"; fi; }
sha16() { { shasum -a 256 "$1" 2>/dev/null || sha256sum "$1"; } | cut -c1-16; }
MAX_LOAD=${BENCH_MAX_LOAD:-3}

CASES="k72r turn river river2k report play_turn play_river save conc_turn4 treebuild \
tables_cold tables_warm fgs_ft6_1 fgs_ft9_1 fgs_ft8nl_1 fgs_ft6ko_1 fgs_ft6_2 fgs_ft9_2 fgs_ft8nl_2 fgs_ft6ko_2 \
fgs_ft6_3 fgs_ft9_3 fgs_ft8nl_3 fgs_ft6ko_3 mtt150 mtt1000 nash6 mc6 mc6_det play100 conc_fgs4 conc_nash6_4"
LONG="fgs_ft9_3 fgs_ft8nl_3"

BB_DEF="99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o"
BTN_OPEN="22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"
NASH6='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","all-in"]},"iterations":300,"nodes":{"depth":1}}'
MC6='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","3x","all-in"]},"engine":"monte_carlo","iterations":20000000,"nodes":{"depth":1}}'
# mc6's spot on one thread with a fixed seed (2M deals): Monte Carlo is repeatable only single-threaded, so this is
# the answer check for the Monte Carlo engine; mc6 stays the multi-threaded timing case.
MC6_DET='{"stacks":[2500,2500,2500,2500,2500,2500],"big_blind":100,"small_blind":50,"ante":100,"ante_type":"bb_ante_first","tree":{"type":"simple","preflop_sizes":["2.2bb","3x","all-in"]},"engine":"monte_carlo","iterations":2000000,"threads":1,"seed":7,"nodes":{"depth":1}}'
PLAY100='{"stack_bb":100,"ante":"live","seed":1,"stateless":true,"first_button":"theta"}'

desc() {
  case $1 in
    k72r) echo "postflop: theta-check flop_srp20 (Kh7d2c, pot 1000, stack 3500, 33/75 %+all-in, to 0.3 % pot), 11 threads" ;;
    turn) echo "postflop: turn_srp (Kh7d2c5s, pot 1000, stack 2000)" ;;
    river) echo "postflop: river_srp (~6 ms)" ;;
    river2k) echo "postflop: river_srp, exactly 2000 iterations" ;;
    report) echo "postflop_report, 13 quick flops, 100bb SRP (pot 6, stack 97), report defaults" ;;
    play_turn) echo "Play's exact turn re-solve (100bb, blinds 100/200, BTN 2.5bb, BB call, checked to the turn)" ;;
    play_river) echo "Play's exact river re-solve (same line, checked to the river)" ;;
    save) echo ".theta save + load of turn_srp after 100 iterations" ;;
    conc_turn4) echo "4 x turn_srp at once, 2 threads each (round wall, summed CPU / RSS)" ;;
    treebuild) echo "K72r tree alone (pf_mem flop_srp20: build + walk)" ;;
    tables_cold) echo "preflop tables load (2-way, 3-way, FGS) into an empty table cache (decode + write)" ;;
    tables_warm) echo "preflop tables load from a filled table cache (mapped)" ;;
    fgs_*) local s=${1#fgs_}; echo "FGS depth ${s##*_}, ${s%_*} (fgs_bench; blinds 1000/2000)" ;;
    mtt150|mtt1000) echo "MTT ICM (DE-ICM) Nash tree, ft9 + ${1#mtt} others, 27 paid, 2.2bb open + one flat" ;;
    nash6) echo "enumerated 6-max 25bb, 2.2bb / all-in, 300 iterations, chip EV" ;;
    mc6) echo "Monte Carlo 6-max 25bb, 2.2bb / 3x / all-in, 20M deals, every core (timing; fingerprint not compared)" ;;
    mc6_det) echo "mc6's spot, one thread, seed 7, 2M deals (repeatable: the Monte Carlo answer check)" ;;
    play100) echo "Play preflop blueprint build (play_new 100bb, live ante, empty THETA_PLAY_DIR)" ;;
    conc_fgs4) echo "4 x fgs_bench ft9 2 at once, 2 threads each" ;;
    conc_nash6_4) echo "4 x nash6 at once, 2 threads each" ;;
    *) return 1 ;;
  esac
}

# The night window for timings: 0 inside it (or with BENCH_ANYTIME=1).
WINDOW=${BENCH_WINDOW:-22-8}
in_window() {
  local h from=${WINDOW%-*} to=${WINDOW#*-}
  h=$((10#$(date +%H)))
  if [ "$from" -le "$to" ]; then [ "$h" -ge "$from" ] && [ "$h" -lt "$to" ]; else [ "$h" -ge "$from" ] || [ "$h" -lt "$to" ]; fi
}
require_window() {
  [ "${BENCH_ANYTIME:-}" = 1 ] && return 0
  in_window && return 0
  echo "bench.sh: timings run in the night window ${WINDOW%-*}:00-${WINDOW#*-}:00 (BENCH_WINDOW), so they never share the" >&2
  echo "  machine with daytime builds and merges; it is $(date +%H:%M). Run it in the window, or set BENCH_ANYTIME=1" >&2
  echo "  to time now anyway (others' builds then wait for your lock)." >&2
  exit 4
}
# wait: returns once no one else's timing run holds the lock. In the window any holder counts (the speed pass may be
# between cases); by day only a lock marked `timing`. Our own outer lock (BENCH_LOCK_OWNER) never counts.
# A holder that is only waiting for quiet (`quiet_wait`) never counts, nor one past BENCH_HOLD_MAX (header).
HOLD_MAX=${BENCH_HOLD_MAX:-2700}
mtime() { stat -f %m "$1" 2>/dev/null || stat -c %Y "$1" 2>/dev/null; }
cmd_wait() {
  local n=0 owner since
  while [ -d "$LOCK" ]; do
    owner=$(cat "$LOCK/owner" 2>/dev/null || true)
    [ -n "${BENCH_LOCK_OWNER:-}" ] && [ "$owner" = "$BENCH_LOCK_OWNER" ] && return 0
    in_window || [ -f "$LOCK/timing" ] || return 0
    if [ -f "$LOCK/quiet_wait" ]; then
      [ $n = 0 ] || echo "   benchmark lock holder ${owner:-?} is waiting for a quiet machine: not waiting for it"; return 0
    fi
    since=$(mtime "$LOCK/since")
    if [ -n "$since" ] && [ $(( $(date +%s) - since )) -ge "$HOLD_MAX" ]; then
      echo "   benchmark lock held by ${owner:-?} for over $((HOLD_MAX / 60)) min of timing (BENCH_HOLD_MAX): not waiting any more"
      return 0
    fi
    lock_owner_alive || { [ $n -ge 2 ] && return 0; }
    [ $n = 0 ] && echo "   benchmark lock held by ${owner:-?}$([ -f "$LOCK/timing" ] && echo ' (timing)'); waiting"
    n=$((n + 1)); sleep 30
  done
}

is_in() { case " $2 " in *" $1 "*) return 0 ;; esac; return 1; }
usage() { sed -n '2,/^set -u/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 2; }

# ---------------------------------------------------------------- lock
# The lock comes first, the quiet machine second (refactor phase 6): a runner takes the lock (mkdir, atomic) before
# it does anything else, and only then waits for the machine to be quiet. Two runners can no longer both see a quiet
# machine and start together, and a runner's own preparation (or, under `bench.sh lock`, its build) runs inside the
# lock. A lock whose owner process is gone is removed (a crashed run no longer blocks everyone). An outer
# `bench.sh lock CMD` exports BENCH_LOCK_OWNER; a nested `run` / `ab` under it reuses the lock instead of waiting for
# itself, and leaves releasing it to the outer one.
OWNER="bench.sh $$ $(date +%s)"
OUTER_LOCK=""
release_lock() { [ -z "$OUTER_LOCK" ] && [ "$(cat "$LOCK/owner" 2>/dev/null)" = "$OWNER" ] && rm -rf "$LOCK"; return 0; }
lock_owner_alive() { # the lock's owner process still runs (owner file: "bench.sh PID START" or anything else)
  local owner pid
  owner=$(cat "$LOCK/owner" 2>/dev/null) || return 0
  pid=$(echo "$owner" | awk '$1 == "bench.sh" {print $2}')
  [ -z "$pid" ] && return 0        # another tool's lock (or the owner file not written yet): trust it
  kill -0 "$pid" 2>/dev/null
}
take_lock() {
  if [ -n "${BENCH_LOCK_OWNER:-}" ] && [ "$(cat "$LOCK/owner" 2>/dev/null)" = "$BENCH_LOCK_OWNER" ]; then
    OUTER_LOCK=1; OWNER=$BENCH_LOCK_OWNER
    echo "lock held by the outer bench.sh lock ($OWNER)"
  else
    local waited=0
    until mkdir "$LOCK" 2>/dev/null; do
      if [ $waited -ge 30 ] && ! lock_owner_alive; then
        echo "bench.sh: removing a stale lock ($(cat "$LOCK/owner" 2>/dev/null))" >&2; rm -rf "$LOCK"; continue
      fi
      [ $((waited % 300)) = 0 ] && echo "waiting for the benchmark lock ($(cat "$LOCK/owner" 2>/dev/null || echo 'no owner file'))"
      sleep 15; waited=$((waited + 15))
    done
    echo "$OWNER" > "$LOCK/owner"
    trap release_lock EXIT
    trap 'release_lock; exit 130' INT TERM
    echo "lock taken $(date +%T)"
  fi
  wait_quiet
}
# Waits (holding the lock) until no rustc / cargo runs and the 1-minute load is under MAX_LOAD; BENCH_NO_WAIT skips
# it. BENCH_QUIET_MAX=SECONDS gives up after that long: the lock is released and bench.sh exits 3 (report a busy
# machine instead of timing on one).
# While it waits the lock carries `quiet_wait` (builds do not wait for it, header); once quiet, `since` (the hold
# cap's start). Past BENCH_QUIET_MAX (default 1800 s) it times anyway: BENCH_NOISY=1 is exported and run / ab write
# `noisy: ...` into meta.txt; with BENCH_QUIET_STRICT=1 it gives up instead (lock released, exit 3).
wait_quiet() {
  [ -n "${BENCH_NO_WAIT:-}" ] && { [ -f "$LOCK/since" ] || : > "$LOCK/since"; return 0; }
  local start=$SECONDS load max=${BENCH_QUIET_MAX:-1800}
  : > "$LOCK/quiet_wait"
  while true; do
    load=$(load1)
    if ! running rustc && ! running -x cargo && awk "BEGIN {exit !(${load:-0} < $MAX_LOAD)}"; then break; fi
    if [ $((SECONDS - start)) -ge "$max" ]; then
      if [ "${BENCH_QUIET_STRICT:-}" = 1 ]; then
        echo "bench.sh: the machine was not quiet within ${max} s (load $load); giving up" >&2
        release_lock; exit 3
      fi
      echo "bench.sh: the machine was not quiet within ${max} s (load $load); timing anyway, marked noisy" >&2
      export BENCH_NOISY=1 BENCH_NOISY_WHY="not quiet within ${max} s (load $load at $(date +%T))"
      break
    fi
    sleep 15
  done
  rm -f "$LOCK/quiet_wait"; : > "$LOCK/since"
  [ -n "${BENCH_NOISY:-}" ] || echo "quiet $(date +%T), load $(loadavg)"
}

# lock [--quiet] CMD ARGS: run CMD holding the lock, e.g. a build followed by `bench.sh run` (which reuses the lock
# and waits for quiet after the build); with --quiet the quiet wait comes before CMD (a script that times things).
cmd_lock() {
  [ $# -ge 1 ] || usage
  local quiet=""
  [ "$1" = --quiet ] && { quiet=1; shift; require_window; }
  [ "$1" = -- ] && shift
  local saved=${BENCH_NO_WAIT:-}
  if [ -n "$quiet" ]; then
    take_lock                 # CMD measures right away: the quiet wait comes first
  else
    BENCH_NO_WAIT=1 take_lock # the quiet wait comes after CMD's own build, in the nested run
  fi
  BENCH_NO_WAIT=$saved; [ -z "$saved" ] && unset BENCH_NO_WAIT
  [ -n "$quiet" ] && : > "$LOCK/timing"
  export BENCH_LOCK_OWNER="$OWNER"
  "$@"
}

# ---------------------------------------------------------------- running
findbin() {
  local b
  for b in "$BIN/$1" "$BIN/$1.exe" "$BIN/examples/$1" "$BIN/examples/$1.exe"; do
    [ -x "$b" ] && [ -f "$b" ] && { echo "$b"; return 0; }
  done
  echo "bench.sh: $1 not found in $BIN or $BIN/examples" >&2
  return 1
}

now() { perl -MTime::HiRes=time -e 'printf "%.3f\n", time' 2>/dev/null || snake "$UTIL" now; }

# T CMD...: the command under /usr/bin/time -l (GNU: -v; Git Bash: bash's `time`), stdout to $o, the timing to $tm
# (set by launch).
T() {
  case $TIME_KIND in
    bsd) /usr/bin/time -l "$@" > "$o" 2> "$tm" ;;
    gnu) /usr/bin/time -v "$@" > "$o" 2> "$tm" ;;
    # windows: stats() reads its "2.:00" as 3.000 s (its function sec, from branch theta-bench-bash-time)
    *) local TIMEFORMAT='%R real %U user %S sys' s
       { time "$@" > "$o" 2> "$tm.err"; } 2> "$tm"; s=$?; cat "$tm.err" >> "$tm"; rm -f "$tm.err"; return $s ;;
  esac
}

# launch CASE TAG: one process of a (non-concurrent) case; outputs in $W/TAG.{out,time,fp}.
launch() {
  local c=$1 t=$2
  local o="$W/$t.out" tm="$W/$t.time"
  case $c in
    k72r) T "$PF_PERF" flop_srp20 "$W/$t.fp" ;;
    turn) T "$PF_PERF" turn_srp "$W/$t.fp" ;;
    river) T "$PF_PERF" river_srp "$W/$t.fp" ;;
    river2k) (export PF_PERF_ITERS=2000; T "$PF_PERF" river_srp "$W/$t.fp") ;;
    report) T "$THETA" --json call postflop_report "@$W/report.json" ;;
    play_turn) T "$PF_PERF_PLAY" turn ;;
    play_river) T "$PF_PERF_PLAY" river ;;
    save) T "$PF_PERF" save turn_srp "$W/$t.theta"; local s=$?; rm -f "$W/$t.theta"; return $s ;;
    treebuild) T "$PF_MEM" flop_srp20 ;;
    tables_cold)
      rm -rf "$W/cold"
      (export THETA_TABLE_CACHE_DIR="$W/cold"; T "$FGS" tables); local s=$?; rm -rf "$W/cold"; return $s ;;
    tables_warm) T "$FGS" tables ;;
    fgs_*) local s=${c#fgs_}; (export FGS_BENCH_DUMP="$W/$t.dump"; T "$FGS" "${s%_*}" "${s##*_}" 1) ;;
    mtt*) (export FGS_BENCH_DUMP="$W/$t.dump"; T "$FGS" "$c" 0 1) ;;
    nash6) T "$THETA" --json call nash "$NASH6" ;;
    mc6) T "$THETA" --json call nash "$MC6" ;;
    mc6_det) T "$THETA" --json call nash "$MC6_DET" ;;
    play100)
      rm -rf "$W/play.$t"; mkdir -p "$W/play.$t"
      (export THETA_PLAY_DIR="$W/play.$t"; T "$THETA" --json call play_new "$PLAY100"); local s=$?; rm -rf "$W/play.$t"; return $s ;;
    *) echo "bench.sh: unknown case $c" >&2; return 2 ;;
  esac
}

# fingerprint CASE TAG
fingerprint() {
  local c=$1 t=$2
  case $c in
    k72r|turn|river|river2k) sha16 "$W/$t.fp" 2>/dev/null ;;
    treebuild) sha16 "$W/$t.out" ;;
    save|play_turn|play_river) snake "$UTIL" fp-last-json "$W/$t.out" ;;
    report) snake "$UTIL" fp-json "$W/$t.out" --report ;;
    tables_*|fgs_*|mtt*) grep -o 'checksum [^ ]*' "$W/$t.out" | tail -1 | cut -d' ' -f2 ;;
    nash6|mc6|mc6_det|play100) snake "$UTIL" fp-json "$W/$t.out" ;;
  esac
}

# stats TAG -> "wall cpu rss footprint" (bytes; GNU time reports kB and no footprint, bash's time no memory)
stats() {
  # sec: bash's `time` carries a rounded digit no further than its own place and writes 3.000 s as "2.:00" (Windows CI,
  # 2026-12-24): the ":" (the character after 9) is a ten in that place.
  awk 'function sec(x,  i, c, v, k) {if (x !~ /:/) return x + 0; k = index(x, "."); v = 0
         for (i = 1; i <= length(x); i++) {c = substr(x, i, 1); if (c != ".") v = v * 10 + (c == ":" ? 10 : c)}
         return k ? v / 10 ^ (length(x) - k) : v}
       / real /{w=($1 ~ /:/ ? sprintf("%.3f", sec($1)) : $1); u=sec($3)+sec($5)} /maximum resident set size/{m=$1} /peak memory footprint/{p=$1}
       /Elapsed \(wall clock\) time/{n=split($NF, a, ":"); w=0; for (i = 1; i <= n; i++) w = w * 60 + a[i]}
       /User time \(seconds\)/{u+=$NF} /System time \(seconds\)/{u+=$NF} /Maximum resident set size \(kbytes\)/{m=$NF*1024}
       END{printf "%s\t%.2f\t%d\t%d", w, u, m, p}' "$W/$1.time"
}

# keep the first repeat's outputs only (they can be large)
tidy() { [ "$2" = 1 ] || rm -f "$W/$1".*; }

run_single() { # CASE REP
  local c=$1 r=$2 t="$1.$2" fp st
  launch "$c" "$t"; st=$?
  if [ $st -ne 0 ]; then fp=FAILED; else fp=$(fingerprint "$c" "$t"); [ -n "$fp" ] || fp=-; fi
  local s; s=$(stats "$t")
  printf '%s\t%s\t0\t%s\t%s\t%s\n' "$c" "$r" "$s" "$(echo "$s" | cut -f3)" "$fp" >> "$OUT/runs.tsv"
  printf '%-14s rep %s  wall %s  cpu %s  rss %s  fp %s\n' "$c" "$r" "$(echo "$s" | cut -f1)" "$(echo "$s" | cut -f2)" "$(echo "$s" | cut -f3)" "$fp"
  tidy "$t" "$r"
}

run_concurrent() { # CASE REP: 4 processes of a sub-case, 2 threads each
  local c=$1 r=$2 sub j
  case $c in
    conc_turn4) sub=turn ;;
    conc_fgs4) sub=fgs_ft9_2 ;;
    conc_nash6_4) sub=nash6 ;;
  esac
  local start end pids=""
  start=$(now)
  for j in 1 2 3 4; do
    (export RAYON_NUM_THREADS=2 THETA_THREADS=2; launch "$sub" "$c.$r.$j") &
    pids="$pids $!"
  done
  local failed=0 p
  for p in $pids; do wait "$p" || failed=1; done
  end=$(now)
  local wall cpu=0 rss=0 foot=0 maxrss=0 fp="" first="" s fpj
  wall=$(awk -v a="$start" -v b="$end" 'BEGIN{printf "%.3f", b - a}')
  for j in 1 2 3 4; do
    s=$(stats "$c.$r.$j")
    fpj=$(fingerprint "$sub" "$c.$r.$j"); [ -n "$fpj" ] || fpj=-
    [ $failed = 1 ] && fpj=FAILED
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$c" "$r" "$j" "$s" "$(echo "$s" | cut -f3)" "$fpj" >> "$OUT/runs.tsv"
    cpu=$(awk -v a="$cpu" -v b="$(echo "$s" | cut -f2)" 'BEGIN{printf "%.2f", a + b}')
    m=$(echo "$s" | cut -f3); rss=$((rss + m)); foot=$((foot + $(echo "$s" | cut -f4))); [ "$m" -gt "$maxrss" ] && maxrss=$m
    if [ -z "$first" ]; then first=$fpj; fp=$fpj; elif [ "$fpj" != "$first" ]; then fp=MISMATCH; fi
  done
  printf '%s\t%s\t0\t%s\t%s\t%s\t%s\t%s\t%s\n' "$c" "$r" "$wall" "$cpu" "$rss" "$foot" "$maxrss" "$fp" >> "$OUT/runs.tsv"
  printf '%-14s rep %s  round wall %s  cpu %s  rss sum %s max %s  fp %s\n' "$c" "$r" "$wall" "$cpu" "$rss" "$maxrss" "$fp"
  # keep the first process of the first repeat
  for j in 1 2 3 4; do [ "$r.$j" = 1.1 ] || rm -f "$W/$c.$r.$j".*; done
  return 0
}

# parse_run_options [--reps N] [--only a,b] [--skip a,b] [--skip-long] -> $reps, $sel
parse_run_options() {
  reps=3
  local only="" skip="" skiplong=""
  while [ $# -gt 0 ]; do
    case $1 in
      --reps) reps=$2; shift 2 ;;
      --only) only=$(echo "$2" | tr ',' ' '); shift 2 ;;
      --skip) skip=$(echo "$2" | tr ',' ' '); shift 2 ;;
      --skip-long) skiplong=1; shift ;;
      *) echo "bench.sh: unknown option $1" >&2; usage ;;
    esac
  done
  local c
  sel=""
  for c in $only $skip; do is_in "$c" "$CASES" || { echo "bench.sh: unknown case $c (bench.sh list)" >&2; exit 2; }; done
  for c in $CASES; do
    if [ -n "$only" ]; then is_in "$c" "$only" || continue; fi
    is_in "$c" "$skip" && continue
    [ -n "$skiplong" ] && is_in "$c" "$LONG" && continue
    sel="$sel $c"
  done
}

# prepare_side BIN_DIR OUT_DIR: checks the programs, creates OUT_DIR (raw/, runs.tsv header, meta.txt).
prepare_side() {
  local bin out
  bin=$(apath "$1") || exit 2
  mkdir -p "$2/raw"
  out=$(apath "$2")
  local prog
  for prog in $(needed_programs); do ( BIN=$bin; findbin "$prog" >/dev/null ) || exit 2; done
  printf '{"spot":{"pot":6,"stack":97,"oop_range":"%s","ip_range":"%s"},"flops":"quick"}' "$BB_DEF" "$BTN_OPEN" > "$out/raw/report.json"
  [ -f "$out/runs.tsv" ] || printf 'case\trep\tproc\twall_s\tcpu_s\trss_bytes\tfootprint_bytes\trss_max_bytes\tfingerprint\n' > "$out/runs.tsv"
  {
    echo "date: $(date '+%Y-%m-%d %H:%M:%S %Z')"
    echo "host: $(sysctl -n machdep.cpu.brand_string 2>/dev/null || sed -n 's/^model name[^:]*: //p' /proc/cpuinfo 2>/dev/null | head -1 || uname -m), $(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null) cpus, $(( $(sysctl -n hw.memsize 2>/dev/null || awk '/^MemTotal/{print $2 * 1024}' /proc/meminfo 2>/dev/null || echo 0) >> 30 )) GB"
    echo "os: $(sw_vers -productVersion 2>/dev/null || uname -sr)"
    echo "git: $(git -C "$HERE" rev-parse --short HEAD 2>/dev/null)$(git -C "$HERE" diff --quiet -- "$HERE/../crates" 2>/dev/null || echo ' (crates modified)')"
    echo "bin: $bin"
    echo "reps: $reps"
    echo "cases:$sel"
    echo "env: THETA_CACHE=off THETA_TUNE=off; preflop tables from $out/raw/warm (tables_cold: an empty directory)"
  } > "$out/meta.new"
  if [ -f "$out/meta.txt" ]; then { cat "$out/meta.txt"; echo "---"; cat "$out/meta.new"; } > "$out/meta.tmp" && mv "$out/meta.tmp" "$out/meta.txt"; rm -f "$out/meta.new"; else mv "$out/meta.new" "$out/meta.txt"; fi
}

# The programs the selected cases ($sel) run (fgs_bench always: it warms the table cache).
needed_programs() {
  local c need="fgs_bench"
  for c in $sel; do
    case $c in
      k72r|turn|river|river2k|save|conc_turn4) need="$need pf_perf" ;;
      treebuild) need="$need pf_mem" ;;
      play_turn|play_river) need="$need pf_perf_play" ;;
      report|nash6|mc6|mc6_det|play100|conc_nash6_4) need="$need theta" ;;
    esac
  done
  echo "$need" | tr ' ' '\n' | sort -u
}

# use_side BIN_DIR OUT_DIR: the programs and output folders of one side for launch / run_single (a program the
# selected cases do not need may be missing).
use_side() {
  BIN=$(apath "$1")
  OUT=$(apath "$2")
  W=$OUT/raw
  THETA=$(findbin theta 2>/dev/null || echo "$BIN/theta")
  PF_PERF=$(findbin pf_perf 2>/dev/null || echo "$BIN/pf_perf")
  PF_MEM=$(findbin pf_mem 2>/dev/null || echo "$BIN/pf_mem")
  PF_PERF_PLAY=$(findbin pf_perf_play 2>/dev/null || echo "$BIN/pf_perf_play")
  FGS=$(findbin fgs_bench 2>/dev/null || echo "$BIN/fgs_bench")
  export THETA_TABLE_CACHE_DIR="$W/warm"
}

clean_env() {
  # THETA_X86_LEVEL=baseline: every program runs as given (a baseline x86_64 build would otherwise start the x86-64-v3
  # copy next to it, the default since 2026-12-20), so `ab` times the two builds it is handed.
  export THETA_CACHE=off THETA_TUNE=off THETA_X86_LEVEL=baseline
  unset THETA_COMPAT THETA_FGS THETA_ICM THETA_ENDS THETA_THREADS THETA_TABLE_CACHE THETA_TABLE_CACHE_DIR RAYON_NUM_THREADS PF_PERF_ITERS FGS_BENCH_DUMP
}

run_case_rep() { # CASE REP
  case $1 in
    conc_*) run_concurrent "$1" "$2" ;;
    *) run_single "$1" "$2" ;;
  esac
}

cmd_run() {
  [ $# -ge 2 ] || usage
  local bin=$1 out=$2; shift 2
  parse_run_options "$@"
  require_window
  take_lock
  : > "$LOCK/timing"
  clean_env
  prepare_side "$bin" "$out"
  use_side "$bin" "$out"
  echo "load at start: $(loadavg)" >> "$OUT/meta.txt"
  [ -z "${BENCH_NOISY:-}" ] || echo "noisy: ${BENCH_NOISY_WHY:-the machine was not quiet}" >> "$OUT/meta.txt"
  # One filled table cache for every preflop case but tables_cold (not timed).
  "$FGS" tables > /dev/null || echo "bench.sh: warming the table cache failed" >&2
  local c r
  for c in $sel; do
    for r in $(seq 1 "$reps"); do
      run_case_rep "$c" "$r"
    done
  done
  rm -rf "$W/warm"
  echo "load at end: $(loadavg)" >> "$OUT/meta.txt"
  release_lock
  snake "$UTIL" summarize "$OUT"
}

cmd_ab() {
  [ $# -ge 3 ] || usage
  local base=$1 new=$2 out=$3; shift 3
  parse_run_options "$@"
  require_window
  take_lock
  : > "$LOCK/timing"
  clean_env
  mkdir -p "$out"
  prepare_side "$base" "$out/base"
  prepare_side "$new" "$out/new"
  local side
  for side in base new; do
    echo "load at start: $(loadavg)" >> "$out/$side/meta.txt"
    [ -z "${BENCH_NOISY:-}" ] || echo "noisy: ${BENCH_NOISY_WHY:-the machine was not quiet}" >> "$out/$side/meta.txt"
    if [ $side = base ]; then use_side "$base" "$out/base"; else use_side "$new" "$out/new"; fi
    "$FGS" tables > /dev/null || echo "bench.sh: warming the table cache failed ($side)" >&2
  done
  local c r first second
  for c in $sel; do
    for r in $(seq 1 "$reps"); do
      # The first side alternates with the repeat (and the case), so neither always runs on a cooler machine.
      if [ $(( (r + ${#c}) % 2 )) = 0 ]; then first=base; second=new; else first=new; second=base; fi
      for side in $first $second; do
        if [ $side = base ]; then use_side "$base" "$out/base"; else use_side "$new" "$out/new"; fi
        printf '%-5s ' "$side"
        run_case_rep "$c" "$r"
      done
    done
  done
  for side in base new; do
    rm -rf "$out/$side/raw/warm"
    echo "load at end: $(loadavg)" >> "$out/$side/meta.txt"
  done
  release_lock
  snake "$UTIL" summarize "$out/base" > /dev/null
  snake "$UTIL" summarize "$out/new" > /dev/null
  # BENCH_WARN_PERF=1 (the nightly): a speed or memory change only warns; a changed answer still exits 1
  snake "$UTIL" compare --tol ${BENCH_WARN_PERF:+--warn-perf} "$out/base" "$out/new"
}

case ${1:-} in
  list)
    for c in $CASES; do
      l=""; is_in "$c" "$LONG" && l=" [long]"
      printf '%-14s %s%s\n' "$c" "$(desc "$c")" "$l"
    done ;;
  run) shift; cmd_run "$@" ;;
  compare) shift; [ $# -ge 2 ] || usage; snake "$UTIL" compare "$@" ;;
  ab) shift; cmd_ab "$@" ;;
  lock) shift; cmd_lock "$@" ;;
  wait) cmd_wait ;;
  *) usage ;;
esac
