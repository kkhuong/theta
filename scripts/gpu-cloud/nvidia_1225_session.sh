#!/usr/bin/env bash
# The NVIDIA run of 2026-12-25 and 26 on one card, run INSIDE the container by scripts/gpu-cloud/runpod.sh (`run --script`, image nvidia/cuda:12.8.1-base-ubuntu24.04): the CUDA suites
# nobody has run yet, a short list on Vulkan, reduced against full 16-bit trees, theta tune, and what its choices are worth against timed solves.
#
# Every step has its own time limit, a failed one is written down and the next one starts, and after each the results are packed again
# (/root/theta-bench/done names the archive, which `runpod.sh fetch` reads from a running pod) and the step's own logs go to the pod's log as a THETA-STEP block, so a pod that dies loses
# one step. Steps that no longer fit before THETA_BENCH_MINUTES are skipped, the least needed ones last in the order below.
#
#   nvidia_1225_session.sh             the pod
#   nvidia_1225_session.sh --plan      the steps with their limits and estimates; runs nothing
#   nvidia_1225_session.sh --rehearse  a machine without a card: every test filter must name tests (`--list` of the Vulkan build; the CUDA build fetches
#                                      its own LLVM, so names with `cuda` are looked for in the source), the timing scripts run small on software Vulkan, nothing is installed. OUT, CARGO_TARGET_DIR and the environment are the caller's.
#
# THETA_BENCH_SKIP_MAIN=1 (the second pod): without the suites that passed on the first one (2026-12-25: 3-way and Monte Carlo locks, saves, the other CUDA suites), with the 16-bit codes again,
# judged by the device's own arithmetic. The first pod built no program (`nice` cannot run a shell function), so everything timed is the second one's.
#
# Launch (the coordinator, never from here; 80 minutes, hard stop at 110): the mirror's commit has the code, this script goes along as a patch.
#   export THETA_BENCH_SKIP_MAIN=1 THETA_POD_IMAGE=nvidia/cuda:12.8.1-base-ubuntu24.04 THETA_POD_DISK=80 THETA_CODE_MIRROR_PAIR=6ff271a11:25388c2db1ebccc30ad154debed5c734239f2a99
#   scripts/gpu-cloud/runpod.sh run --gpu "NVIDIA GeForce RTX 4090" --cloud secure --minutes 80 --retries 1 --code --script scripts/gpu-cloud/nvidia_1225_session.sh --dry-run   (then --yes)
#
# No key, nothing private: the pod holds the public mirror's commit. No ante in the postflop spots; device-times.mjs names its preflop antes.
set -uo pipefail
MODE=${1:-run}
THETA=$(cd "$(dirname "$0")/../.." && pwd)
END=$(( $(date +%s) + ${THETA_BENCH_MINUTES:-80} * 60 ))
FEATS=gpu-cubecl,gpu-cubecl-cuda
SECOND=${THETA_BENCH_SKIP_MAIN:-0}
export DEBIAN_FRONTEND=noninteractive CARGO_TERM_COLOR=never THETA_DEVICE_WARNINGS=off THETA_NO_UPDATE_CHECK=1
say() { echo "[nvidia $(date -u +%H:%M:%S)] $*"; }

if [ "$MODE" = run ]; then
  export CARGO_TARGET_DIR=/root/theta-target THETA_GPU_TEST=1 WGPU_BACKEND=vulkan THETA_GPU_ADAPTER=nvidia
  SLUG=$(nvidia-smi --query-gpu=name --format=csv,noheader | head -1 | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g')
  # (`runpod.sh fetch` takes archives whose folder starts gpu_tests_ or gpu_cloud_, no other name.)
  OUT=/root/gpu_tests_$(date -u +%Y-%m-%dT%H%M)_$SLUG
elif [ "$MODE" = --rehearse ]; then
  FEATS=gpu-cubecl
  OUT=${OUT:?OUT: a folder for the rehearsal}
else
  OUT=$(mktemp -d); trap 'rm -rf "$OUT"' EXIT
fi
mkdir -p "$OUT/raw"
STEPS=$OUT/steps.tsv
printf 'step\tseconds\tlimit\tresult\n' > "$STEPS"

pack() { # the whole folder so far, where `runpod.sh fetch` finds it
  [ "$MODE" = run ] || return 0
  { cat "$OUT/machine.txt" 2>/dev/null; echo; cat "$STEPS"; } > "$OUT/summary.txt"
  mkdir -p /root/theta-bench
  local tgz; tgz=/root/$(basename "$OUT").tgz # (the archive's name is the folder's: the launcher looks for the folder by it)
  tar -C /root -czf "$tgz.part" "$(basename "$OUT")" && mv "$tgz.part" "$tgz"
  cp "$OUT/summary.txt" /root/theta-bench/summary.txt
  echo "$tgz" > /root/theta-bench/done
}
step_block() { # NAME: its logs in the pod's log, where they are small enough
  [ "$MODE" = run ] || return 0
  local b; b=$(cd "$OUT/raw" && tar -czf - "$1".* 2>/dev/null | base64 -w 1000)
  [ ${#b} -lt 200000 ] && printf '=====THETA-STEP %s=====\n%s\n=====THETA-STEP-DONE=====\n' "$1" "$b"
}
# NAME LIMIT_SECONDS ESTIMATE_SECONDS COMMAND...: one step. Its output is raw/NAME.txt.
step() {
  local name=$1 limit=$2 est=$3 left t0 rc; shift 3
  if [ "$MODE" = --plan ]; then printf '%-22s estimate %4d s, limit %5d s\n' "$name" "$est" "$limit"; TOTAL=$((${TOTAL:-0} + est)); return 0; fi
  left=$((END - $(date +%s)))
  if [ "$left" -lt "$est" ] && [ "$MODE" = run ]; then
    say "$name: skipped, $left s left"; printf '%s\t0\t%s\tskipped: %s s left\n' "$name" "$limit" "$left" >> "$STEPS"; return 0
  fi
  [ "$limit" -gt "$left" ] && limit=$left
  say "$name (at most $limit s)"
  t0=$(date +%s)
  STEP_LIMIT=$limit "$@" > "$OUT/raw/$name.txt" 2>&1; rc=$?
  local how=ok; [ $rc = 124 ] || [ $rc = 137 ] && how="out of time"; [ $rc != 0 ] && [ "$how" = ok ] && how="FAILED ($rc)"
  printf '%s\t%s\t%s\t%s\n' "$name" $(($(date +%s) - t0)) "$limit" "$how" >> "$STEPS"
  say "$name: $how"
  grep -aE "^test .*FAILED|^test result|panicked at|^error|strategy sums on this device|the nearest way|^RESULT|^PASS|^FAIL|^ALONE|no test passed" "$OUT/raw/$name.txt" | cut -c1-240 | head -30
  pack; step_block "$name"
}
within() { timeout -k 10 "$STEP_LIMIT" "$@"; }

# A group of tests; a filter that names none fails. PACKAGE TARGETS... -- FILTERS...
suite() {
  local pkg=$1; shift; local targets=()
  while [ "$1" != -- ]; do targets+=("$1"); shift; done; shift
  if [ "$MODE" = --rehearse ]; then
    local f n
    for f in "$@"; do
      case $f in *cuda*)
        n=$(grep -rhoE "fn [a-z0-9_]*${f##*::}[a-z0-9_]*\(\)" "crates/$pkg/src" | wc -l)
        echo "$pkg: $f names $n tests in the source"; [ "$n" -gt 0 ] || return 1; continue ;;
      esac
      n=$(within cargo test --offline --profile fast-test --locked -p "$pkg" --features "$FEATS" "${targets[@]}" -- "$f" --list 2> "$OUT/raw/list.err" | grep -c ': test$')
      echo "$pkg ${targets[*]}: $f names $n tests"
      [ "$n" -gt 0 ] || { tail -5 "$OUT/raw/list.err"; return 1; }
    done
    return 0
  fi
  export THETA_TEST_PACKAGE=$pkg THETA_ALONE_SECONDS=120
  within bash scripts/ci-gpu-tests.sh --no-fail-fast --features "$FEATS" "${targets[@]}" -- "$@"
}
on() { local rt=$1; shift; THETA_CUBECL_RUNTIME=$rt "$@"; }

packages() {
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq xz-utils nodejs time \
    libvulkan1 vulkan-tools zlib1g-dev libzstd-dev libxml2-dev > /dev/null || return 1
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.101.0 > /dev/null 2>&1
  "$HOME/.cargo/bin/rustc" --version && node --version
}
# One build at a time until the first is through: each unpacks the same LLVM into ~/.local/share/tracel, and two at once corrupt it.
build_tests() {
  [ "$MODE" = --rehearse ] && return 0
  # (One package at a time, with the arguments of its runs: built together their features would join, and every run would build again.)
  local p rc=0 all=("theta-postflop --lib" "theta-postflop --test suit_twins_2way" "theta-preflop --lib" "theta-study --lib" "theta-api --test gpu_multiway_locks --test preflop_mc_gpu")
  [ "$SECOND" = 1 ] && all=("theta-postflop --lib" "theta-postflop --test suit_twins_2way")
  for p in "${all[@]}"; do
    within cargo test --profile fast-test --locked --no-run --features "$FEATS" -p $p || rc=$?
  done
  return $rc
}
# The programs that are timed, beside the test suites (which need one processor). Release, but with thin LTO in 16 parts: the released build's one-part LTO takes a pod's few slow cores most of
# an hour. The kernels are the same; the CPU's side is a few percent slower than released at most, which no choice of device hangs on.
build_release() {
  export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
  cargo build --release --locked -p theta-postflop --features "$FEATS" --example cubecl_bench &&
    cargo build --release --locked -p theta-cli --bin theta -p theta-server --bin theta-website --features "theta-cli/gpu-cubecl-cuda,theta-server/gpu-cubecl-cuda"
}
release_ready() { # waits for build_release
  [ "$MODE" = run ] || return 0
  local t=0
  while [ ! -e /root/release.rc ] && [ $t -lt "$STEP_LIMIT" ]; do sleep 5; t=$((t + 5)); done
  tail -5 "$OUT/raw/release.build.txt"; [ "$(cat /root/release.rc 2>/dev/null)" = 0 ]
}
R=${THETA_REHEARSE_BIN:-${CARGO_TARGET_DIR:-target}/release}
export BIN=$R/examples/cubecl_bench
[ "$MODE" = run ] && export THETA_CUBECL_RUNTIME=cuda # (what the programs take by themselves; the bench names its own path)

locks_3way() { on cuda suite theta-postflop --lib -- gpu3_cubecl_nodelock gpu3_cubecl_timed_unlocks gpu3_cubecl_an_ignored_nodelock; }
api_locks() { on cuda suite theta-api --test gpu_multiway_locks --test preflop_mc_gpu -- lock; }
mc_locks() { on cuda suite theta-preflop --lib -- mc_gpu::tests::locked_hands mc_gpu::tests::a_frequency_target mc_gpu::tests::what_the_locks mc_gpu::cubecl_backend; }
codes() { # RUNTIME: which way the sum is added up is the line "strategy sums on this device"
  mkdir -p "$OUT/raw/codes_dump_$1"; export THETA_CODES_DUMP=$OUT/raw/codes_dump_$1 # (what fits no way, to look at afterwards)
  on "$1" suite theta-postflop --lib -- "$2" gpu_cubecl_16bit_rounding_at_the_second_twin gpu_cubecl_16bit_twins_that_come_back_apart
}
twins_true() { # eight random turns solved on the device in 16 bits: the reported exploitability is the answer's with every suit written out
  on "$1" suite theta-postflop --test suit_twins_2way -- gpu_
}
saves() { on "$1" suite theta-study --lib -- round_trip_tests gpu_solve_is_built; }
saves_short() { on wgpu suite theta-study --lib -- a_reduced_16_bit_file nodelocked_spots_open; }
cuda_2way() { on cuda suite theta-postflop --lib -- gpu_cubecl_cuda gpu_lock_tests gpu_dead_rivers gpu_feature_pairs gpu_fault; }
# A compact flop whose river rows pass 2^32 bytes (4.5 GB of rows): refused before a launch, with a reason, not a crash or an answer.
compact_over_4gb() {
  local m='{"bet":"33,50,100,a","raise":"60"}' said
  local a='{"board":"Kh7d2c","pot":1000,"stack":9700,"oop_range":"99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o","ip_range":"22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo","bets":{"flop":'$m',"turn":'$m',"river":'$m'},"cap":2,"storage":"compact","cache":false,"max_iterations":10'
  if [ "$MODE" = --rehearse ]; then
    "$R/theta" --json call postflop_solve "$a,\"device\":\"cpu\",\"estimate_only\":true,\"memory_mb\":400000}" | jq -c '.estimate | {storage, rows: .memory_parts.rows, memory_bytes}'
    return
  fi
  # memory_mb: above what the GPU's working rows are counted at, so that the kernel's own limit is what answers.
  said=$(THETA_TUNE=off within "$R/theta" --json call postflop_solve "$a,\"device\":\"gpu_only\",\"memory_mb\":400000}" 2>&1); local rc=$?
  echo "exit $rc: $(echo "$said" | tail -c 900)"
  case $rc:$said in
    0:*) echo "FAIL  it was solved"; return 1 ;;
    *"32-bit indices"*) echo "PASS  refused by the kernel's index limit" ;;
    *"device refused"*|*emory*) echo "PASS  refused, for another reason than the index limit (see above)" ;;
    *) echo "FAIL  no refusal with a reason"; return 1 ;;
  esac
}
measured() { # COMMAND...: measure.sh writes down a tree that gave no time and ends well; here that is a failure
  "$@" | tee "$OUT/raw/measured.last"; local rc=${PIPESTATUS[0]}
  ! grep -qE ' tree: |no answer' "$OUT/raw/measured.last" && [ "$(wc -l < "$OUT/raw/measured.last")" -gt 1 ] && return "$rc"
  return 1
}
reduced() { # PATH: 16-bit trees reduced against in full
  local s=results/sixteen_bit_reduced_2026-12-25/measure.sh p=$1
  if [ "$MODE" = --rehearse ]; then REPS=1 TURNS=Kh9h5d2d TURN=turn ITERS=4 measured within bash $s cc_min turns; return; fi
  REPS=3 measured within bash $s "$p"
}
reduced_narrow() { REPS=3 RANGES=narrow TURNS=Ks7d2c5h FLOPS=Ks7d2c measured within bash results/sixteen_bit_reduced_2026-12-25/measure.sh "$1"; }
gains() { COPIES=${COPIES:-8} within bash results/sixteen_bit_reduced_2026-12-25/gain_pairs.sh "$1"; }
tune() { # quick | default
  local f=$OUT/tuning_$1.json q=(); [ "$1" = quick ] && q=(--quick)
  [ "$MODE" = --rehearse ] && { THETA_TUNING_FILE=$f within "$R/theta" --json tune --show | jq -c '{source: (.source // null), keys: keys}'; return; }
  # A pod is never quiet by its load average (its host's): the budgets are the profile's own.
  THETA_TUNE_BUSY=0 THETA_TUNING_FILE=$f within "$R/theta" --json tune ${q[@]+"${q[@]}"} > "$OUT/raw/tune_$1.json"; local rc=$?
  jq -c '.knobs.device.value // .' "$OUT/raw/tune_$1.json" | cut -c1-3000; return $rc
}
# One line a kind of solve: no feature the tuner does not separate is timed twice.
CELLS='^(2-way (river|turn|flop)|2-way turn, big menu|2-way (river|turn), (ICM|FGS depth 2|bunching marginal|bunching exact|exact bunching with ICM|low memory|16-bit|compact|one nodelock|player model)|2-way flop, (16-bit|bunching marginal)|2-way flop monotone, suit symmetry(, 16-bit)?|3-way (river|turn|flop)|3-way (river|turn), (ICM|FGS depth 2|bunching marginal|nodelock)|preflop enumerated, (6|9) players push/fold|preflop Monte Carlo, (3|6|9) players push/fold|preflop enumerated, (6 players push/fold, FGS depth [23]|9 players push/fold, FGS depth 2))$'
times() {
  local more=(); [ "$MODE" = --rehearse ] && more=(--tiny --street river)
  within node scripts/device-times.mjs "$R/theta-website" "$OUT/device_times.jsonl" --only "$CELLS" --reps 2 --minutes $((STEP_LIMIT / 60 - 2)) ${more[@]+"${more[@]}"}
}
# What the card holds in a CUDA solve, from outside (nvidia-smi every 50 ms), and the host's peak, beside the estimate: nine solves of 40 iterations.
memory() {
  local o='"oop_range":"99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o","ip_range":"22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo"'
  local storage spot name board bet b a before pid rc=0 q=(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits)
  local timer=(/usr/bin/time -v); [ -x /usr/bin/time ] || timer=(env)
  nvidia-smi --query-gpu=name,memory.total,driver_version --format=csv
  for storage in f32 16bit compact; do for spot in "turn Kh7d2c5s 33,75" "flop1 Kh7d2c 50" "twotone KhTh4c 50"; do
    read -r name board bet <<< "$spot"; b='{"bet":"'$bet'","raise":"60"}'
    a='{"board":"'$board'","pot":610,"stack":9670,'$o',"cap":2,"bets":{"flop":'$b',"turn":'$b',"river":'$b'},"storage":"'$storage'","device":"gpu_only","accuracy":0,"max_iterations":40,"check_every":20,"cache":false,"memory_mb":100000}'
    before=$("${q[@]}" | head -1); "${q[@]}" -lms 50 > "$OUT/raw/memory.smi" & pid=$!
    timeout -k 5 90 "${timer[@]}" "$R/theta" --no-tune --json call postflop_solve "$a" > "$OUT/raw/memory.out" 2> "$OUT/raw/memory.time" || rc=1
    kill $pid; wait $pid 2> /dev/null
    echo "$name | $storage | card MiB before $before, peak $(sort -n "$OUT/raw/memory.smi" | tail -1) | host peak KiB $(sed -n 's/.*Maximum resident set size (kbytes): //p' "$OUT/raw/memory.time") | $(jq -c '.run | {k: .gpu_kernel, tree: .estimate.memory_bytes, full: .estimate.memory_bytes_full_tree}' "$OUT/raw/memory.out" 2> /dev/null) $(grep -hm1 -i error "$OUT/raw/memory.out" "$OUT/raw/memory.time" | cut -c1-160)"
  done; done
  return $rc
}
choices() { # what auto takes with each tuning file, against the times
  local f n=0; for f in quick default; do
    [ -e "$OUT/tuning_$f.json" ] || [ "$MODE" = --rehearse ] || continue
    n=$((n + 1)); echo "== $f"; THETA_TUNING_FILE=$OUT/tuning_$f.json within node scripts/gpu-cloud/auto_choices.mjs "$R/theta-website" "$OUT/device_times.jsonl" || return 1
  done
  [ $n -gt 0 ] # (no tuning file: nothing was asked)
}

finish() { # the table, and the whole folder in the log
  say "done"; column -t -s "$(printf '\t')" "$STEPS" 2>/dev/null || cat "$STEPS"
  if [ "$MODE" = run ]; then
    pack
    tgz=$(cat /root/theta-bench/done)
    echo; cat "$OUT/summary.txt"
    echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$(sha256sum "$tgz" | cut -d' ' -f1)====="
    base64 -w 1000 "$tgz"
    echo "=====THETA-RESULTS-END====="
    sleep $((${THETA_IDLE_MINUTES:-10} * 60))
  fi
}

cd "$THETA" || exit 2
if [ "$MODE" = run ]; then
  step packages 420 90 packages
  . "$HOME/.cargo/env"
  step vulkan_driver 420 60 within bash scripts/gpu-cloud/nvidia_vulkan.sh "$OUT/raw"
  {
    echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
    echo "mirror_commit: $(git rev-parse HEAD)"
    echo "launched_from: ${THETA_LAUNCHED_FROM:-unknown}"
    echo "gpu: $(nvidia-smi --query-gpu=name,driver_version,power.limit,clocks.max.sm,memory.total --format=csv,noheader | head -1)"
    echo "cpus: $(nproc), quota $(cat /sys/fs/cgroup/cpu.max 2>/dev/null)"
    echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
    rustc --version
  } | tee "$OUT/machine.txt"
elif [ "$MODE" = --plan ]; then
  step packages 420 90 :; step vulkan_driver 420 60 :
fi
step build_tests 1200 300 build_tests
if [ "$MODE" = run ]; then
  rm -f /root/release.rc
  ( renice -n 10 -p "$BASHPID" > /dev/null; build_release > "$OUT/raw/release.build.txt" 2>&1; echo $? > /root/release.rc ) &
fi
# (a) CUDA
if [ "$SECOND" = 0 ]; then
step a_locks_3way 480 90 locks_3way
step a_mc_locks 480 90 mc_locks
step a_api_locks 900 240 api_locks
fi
step a_codes_16bit 480 90 codes cuda gpu_cubecl_cuda_16bit
step b_codes_16bit 420 90 codes wgpu gpu_cubecl_wgpu_16bit
step a_twins_true 300 60 twins_true cuda
step b_twins_true 300 60 twins_true wgpu
if [ "$SECOND" = 0 ]; then
step a_saves 600 240 saves cuda
step a_2way 900 240 cuda_2way
# (b) the same card on Vulkan
step b_locks_3way 420 90 on wgpu suite theta-postflop --lib -- gpu3_cubecl_nodelock
step b_saves 420 120 saves_short
fi
# (c) needs the release build
step release_build 1800 600 release_ready
if [ "$MODE" = run ] && [ "$(cat /root/release.rc 2>/dev/null)" != 0 ]; then
  say "no release build: nothing below can run, so the pod ends here"; finish; exit 1
fi
step a_compact_over_4gb 300 60 compact_over_4gb
step c_reduced_cuda 900 480 reduced cc_cuda
[ "$MODE" = --rehearse ] || step c_narrow_cuda 240 60 reduced_narrow cc_cuda
[ "$MODE" = --rehearse ] || step c_reduced_vulkan 900 480 reduced cc_min
# (d) and (e)
step d_tune_quick 240 120 tune quick
step d_tune_default 900 660 tune default
step e_device_times 1800 1200 times
step e_choices 240 60 choices
[ "$MODE" = --rehearse ] || step f_memory 480 180 memory
# the first to go
[ "$MODE" = --rehearse ] || step c_narrow_vulkan 240 60 reduced_narrow cc_min
[ "$MODE" = --rehearse ] || step c_gain_cuda 600 300 gains cc_cuda

if [ "$MODE" = --plan ]; then echo "all: about $((TOTAL / 60)) min"; exit 0; fi
finish
