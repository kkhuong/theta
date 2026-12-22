#!/usr/bin/env bash
# theta's real-GPU measurement (results/gpu_xplat_2026-12-19/README.md, "The plan for the real-GPU measurement"),
# run INSIDE a rented Linux GPU container (Runpod; any Ubuntu 24.04 machine with an NVIDIA or AMD GPU works).
# Needs no key and no SSH: it builds the checkout it lives in, runs the wgpu kernel's tests and the CPU vs wgpu
# timings, writes results/gpu_cloud_<date>_<gpu>/, and prints them to stdout as a base64 tarball between
#   =====THETA-RESULTS-BEGIN <name>.tgz sha256=<hex>=====   and   =====THETA-RESULTS-END=====
# plus a summary table, so the pod's logs carry everything (decode on the Mac: scripts/gpu-cloud/runpod.sh
# fetch-from-text LOGFILE). Usually started by the pod's start command (scripts/gpu-cloud/README.md):
#
#   bash -c "export DEBIAN_FRONTEND=noninteractive; rm -rf /opt/theta; apt-get update -qq && apt-get install -y -qq
#            git ca-certificates curl >/dev/null && git clone -q https://github.com/kkhuong/theta /opt/theta &&
#            git -C /opt/theta checkout -q $THETA_COMMIT && exec bash /opt/theta/scripts/gpu-cloud/bench_gpu.sh"
#
# Environment (all optional):
#   THETA_BENCH_MINUTES  hard limit for the work (default 60): everything runs under `timeout`; what finished by then
#                        is still packed and printed
#   THETA_IDLE_MINUTES   after printing, wait this long (default 10: time to read the logs), then exit. Under
#                        runpod.sh the pod has restarts NEVER + terminateOnExit, so the exit terminates it; a console
#                        pod restarts the container, finds the done marker (/workspace, when a volume is mounted) and
#                        only prints the results again; 2 minutes at most after a failure (no NVIDIA Vulkan)
#   THETA_BENCH_QUICK=1  a short smoke run (fewer spots and iterations; for checking the pipeline)
#   THETA_BENCH_VULKAN_ONLY=1  only make NVIDIA Vulkan work and verify it (a ~5-minute probe), no build
#   THETA_BENCH_TUNE=0   skip building theta-cli and `theta tune` (about 10 minutes of build)
#   THETA_GPU_ADAPTER    passed through (part of the adapter's name); WGPU_BACKEND defaults to vulkan
#
# No ante anywhere: every spot is postflop, no ante; the dead money is in the pot.
set -uo pipefail

MINUTES=${THETA_BENCH_MINUTES:-60}
IDLE=${THETA_IDLE_MINUTES:-10}
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
STATE=/root/theta-bench
[ -d /workspace ] && [ -w /workspace ] && STATE=/workspace/theta-bench
mkdir -p "$STATE"

say() { echo "[bench $(date -u +%H:%M:%S)] $*"; }

# Print the packed results: the summary, then the tarball between markers (lines of 1000 base64 characters).
print_results() { # tgz
  local tgz=$1 sum
  sum=$(sha256sum "$tgz" | cut -d' ' -f1)
  echo
  [ -f "$STATE/summary.txt" ] && cat "$STATE/summary.txt"
  echo
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$sum====="
  base64 -w 0 "$tgz" | fold -w 1000
  echo
  echo "=====THETA-RESULTS-END====="
  echo
}

idle_then_exit() {
  [ -f "$STATE/failed" ] && [ "$IDLE" -gt 2 ] && IDLE=2
  say "done; waiting ${IDLE} min for the logs to be read, then exiting (terminate the pod now if you have the results)"
  sleep "$((IDLE * 60))"
  exit 0
}

# A restarted container (console pods restart on exit) does not run the benchmark twice.
if [ "${1:-}" != --inner ] && [ -f "$STATE/done" ]; then
  say "results already made in this pod ($STATE/done); printing them again"
  print_results "$(cat "$STATE/done")"
  idle_then_exit
fi

if [ "${1:-}" != --inner ]; then
  say "theta GPU benchmark: hard limit ${MINUTES} min for the work, then ${IDLE} min idle"
  timeout --kill-after=30 "$((MINUTES * 60))" bash "$0" --inner
  rc=$?
  [ $rc -eq 124 ] && say "hit the ${MINUTES}-minute limit; packing what finished"
  [ $rc -ne 0 ] && [ $rc -ne 124 ] && say "benchmark ended with status $rc; packing what finished"
  out=$(cat "$STATE/outdir" 2>/dev/null)
  if [ -n "$out" ] && [ -d "$out" ]; then
    echo "exit status $rc (124: time limit)" > "$out/exit_status.txt"
    tgz="$STATE/$(basename "$out").tgz"
    tar -C "$(dirname "$out")" -czf "$tgz" "$(basename "$out")"
    echo "$tgz" > "$STATE/done"
    print_results "$tgz"
  else
    say "no results folder was made (setup failed early; the log above says why)"
  fi
  idle_then_exit
fi

# ---------------------------------------------------------------------------------------------------------------
# --inner: the work, under the time limit.
set -e
export DEBIAN_FRONTEND=noninteractive
export WGPU_BACKEND=${WGPU_BACKEND:-vulkan}
export CARGO_TERM_COLOR=never
START=$(date +%s)
left() { echo $(( MINUTES * 60 - ($(date +%s) - START) )); }

say "packages (build tools, Vulkan loader, vulkaninfo, Mesa for AMD / Intel)"
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git jq \
  libvulkan1 vulkan-tools mesa-vulkan-drivers pciutils >/dev/null

GPU_NAME=$(nvidia-smi --query-gpu=name --format=csv,noheader 2>/dev/null | head -1 || true)
[ -n "$GPU_NAME" ] || GPU_NAME=$(lspci 2>/dev/null | grep -iE 'vga|3d|display' | grep -ivE 'aspeed|matrox' | head -1 | sed 's/.*: //' || true)
[ -n "$GPU_NAME" ] || GPU_NAME=unknown
SLUG=$(echo "$GPU_NAME" | tr 'A-Z' 'a-z' | sed 's/[^a-z0-9]\{1,\}/_/g; s/^_//; s/_$//' | cut -c1-40)
OUT="$THETA/results/gpu_cloud_$(date -u +%Y-%m-%d)_$SLUG"
mkdir -p "$OUT/raw"
echo "$OUT" > "$STATE/outdir"
say "GPU: $GPU_NAME -> $OUT"

# NVIDIA Vulkan. Runpod's runtime mounts only the compute and utility parts of the driver (phase 0, 2026-12-19: no
# libGLX_nvidia.so.0 even with NVIDIA_DRIVER_CAPABILITIES=all), so nvidia_vulkan.sh adds the same driver version's
# graphics libraries from NVIDIA's installer (extracted, no kernel module) and the ICD, and checks with vulkaninfo.
# Fail fast: without a working NVIDIA Vulkan device nothing else runs (the pod costs cents, not an hour).
if command -v nvidia-smi >/dev/null; then
  say "NVIDIA Vulkan: diagnose, add the driver's graphics libraries if missing, verify"
  if timeout 420 bash "$HERE/nvidia_vulkan.sh" "$OUT/raw"; then
    # one of the two ICD paths is usually absent: cat then exits 1, which pipefail + set -e must not treat as fatal
    icd=$(cat /usr/share/vulkan/icd.d/nvidia_icd.json /etc/vulkan/icd.d/nvidia_icd.json 2>/dev/null | tr -d '\n' | tr -s ' ' | cut -c1-160 || true)
  else
    say "FAILED: no NVIDIA Vulkan device (raw/vulkan_diag.txt, raw/vulkan_setup.txt); aborting before the build"
    echo "vulkan: failed" > "$OUT/machine.txt"
    touch "$STATE/failed"
    { echo "theta GPU benchmark: FAILED, no NVIDIA Vulkan device ($GPU_NAME)"; tail -25 "$OUT/raw/vulkan_setup.txt"; } > "$STATE/summary.txt"
    exit 3
  fi
  # Benchmark the NVIDIA adapter or fail loudly: never time Mesa's llvmpipe (also installed) by mistake.
  export THETA_GPU_ADAPTER=${THETA_GPU_ADAPTER:-nvidia}
  if [ "${THETA_BENCH_VULKAN_ONLY:-0}" = 1 ]; then
    say "THETA_BENCH_VULKAN_ONLY=1: Vulkan works; stopping before the build"
    { echo "vulkan: ok"; echo "nvidia_icd: $icd"; } > "$OUT/machine.txt"
    (nvidia-smi 2>&1 || true) > "$OUT/raw/nvidia-smi.txt"
    { echo "theta Vulkan probe: OK on $GPU_NAME"; grep -E 'deviceName|driverName|driverInfo|apiVersion' "$OUT/raw/vulkaninfo.txt" || true; } > "$STATE/summary.txt"
    exit 0
  fi
elif grep -qiE '(vga|display|3d).*(amd|ati)' < <(lspci 2>/dev/null); then
  export THETA_GPU_ADAPTER=${THETA_GPU_ADAPTER:-amd}
fi

{
  echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "theta_commit: $(git -C "$THETA" rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "gpu: $GPU_NAME"
  echo "nvidia_driver_capabilities: ${NVIDIA_DRIVER_CAPABILITIES:-unset}"
  echo "nvidia_icd: ${icd:-n/a}"
  echo "wgpu_backend: $WGPU_BACKEND"
  echo "theta_gpu_adapter: ${THETA_GPU_ADAPTER:-any}"
  echo "runpod_pod_id: ${RUNPOD_POD_ID:-n/a}"
  echo "runpod_gpu_count: ${RUNPOD_GPU_COUNT:-n/a}"
  echo "cpus: $(nproc)"
  echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
  echo "memory: $(free -g | awk '/Mem:/ {print $2 " GB total, " $7 " GB available"}')"
  echo "kernel: $(uname -r)"
  echo "os: $(. /etc/os-release && echo "$PRETTY_NAME")"
} > "$OUT/machine.txt"
(nvidia-smi 2>&1 || echo "no nvidia-smi") > "$OUT/raw/nvidia-smi.txt"
(nvidia-smi -q 2>&1 | head -80 || true) > "$OUT/raw/nvidia-smi-q.txt"
(vulkaninfo --summary 2>&1 || echo "vulkaninfo failed") > "$OUT/raw/vulkaninfo.txt"
(lscpu 2>&1 || true) > "$OUT/raw/lscpu.txt"
cat "$OUT/machine.txt"
grep -E 'deviceName|driverName|driverInfo|apiVersion|deviceType' "$OUT/raw/vulkaninfo.txt" | sed 's/^/  vulkan: /' || true

say "Rust (rustup, stable, minimal)"
if ! command -v cargo >/dev/null; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
fi
# shellcheck disable=SC1091
. "$HOME/.cargo/env"
rustc --version | tee -a "$OUT/machine.txt"
cd "$THETA"
export CARGO_TARGET_DIR=/root/theta-target

say "build: the kernel's tests and wgpu_bench (--release, --features gpu-wgpu)"
t0=$(date +%s)
cargo build --release --locked -p theta-postflop --features gpu-wgpu --example wgpu_bench 2>&1 | tail -3
cargo test --release --locked -p theta-postflop --features gpu-wgpu --lib --no-run 2>&1 | tail -3
echo "build_seconds_kernel: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
BENCH=$CARGO_TARGET_DIR/release/examples/wgpu_bench

say "correctness: THETA_GPU_TEST=1, the wgpu kernel against the CPU kernel"
set +e
THETA_GPU_TEST=1 cargo test --release --locked -p theta-postflop --features gpu-wgpu --lib -- gpu_wgpu subtree_plan \
  --nocapture --test-threads 1 > "$OUT/raw/tests.txt" 2>&1
TESTS_RC=$?
set -e
grep -E '^test |test result' "$OUT/raw/tests.txt" | tee "$OUT/tests_summary.txt" || true
echo "tests_exit: $TESTS_RC" >> "$OUT/machine.txt"
if [ $TESTS_RC -ne 0 ]; then say "the kernel's tests FAILED (raw/tests.txt); timings still run, but read them with that in mind"; fi

# Iterations per spot (the CPU side runs every iteration, so the big spots get fewer).
iters() {
  if [ "${THETA_BENCH_QUICK:-0}" = 1 ]; then echo 20; return; fi
  case $1 in river_polar) echo 5000 ;; river) echo 1000 ;; river_big) echo 300 ;; river_wide) echo 300 ;; turn) echo 100 ;; esac
}
SPOTS="river_polar river river_big river_wide turn"
[ "${THETA_BENCH_QUICK:-0}" = 1 ] && SPOTS="river_polar river turn"
: > "$OUT/raw/results.jsonl"
bench() { # label env... -- args...
  local label=$1; shift
  local envs=()
  while [ "$1" != -- ]; do envs+=("$1"); shift; done; shift
  say "timing $label: $*"
  if env ${envs[@]+"${envs[@]}"} "$BENCH" "$@" > "$OUT/raw/$label.txt" 2>&1; then :; else echo "status $?" >> "$OUT/raw/$label.txt"; fi
  grep -v '^RESULT ' "$OUT/raw/$label.txt" | tail -2 || true
  grep '^RESULT ' "$OUT/raw/$label.txt" | sed 's/^RESULT //' | jq -c --arg l "$label" '. + {label: $l}' >> "$OUT/raw/results.jsonl" || true
}

say "speed: CPU (all $(nproc) threads) vs wgpu, medians of 3"
for s in $SPOTS; do
  n=$(iters "$s")
  bench "${s}_plain_f32" REPEATS=3 -- "$s" "$n" plain f32
  bench "${s}_icm_f32" REPEATS=3 -- "$s" "$n" icm f32
  bench "${s}_plain_li" REPEATS=3 -- "$s" "$n" plain li
done

say "A/B: one set of sweep rows (THETA_GPU_SUBTREE_NB=1) against two, GPU only"
for s in $SPOTS; do
  bench "${s}_plain_f32_nb1" REPEATS=3 ONLY=gpu THETA_GPU_SUBTREE_NB=1 -- "$s" "$(iters "$s")" plain f32
done

say "A/B: wgpu's bounds-checked shader (THETA_WGPU_CHECKED=1) against the unchecked default, GPU only"
for s in $SPOTS; do
  bench "${s}_plain_f32_checked" REPEATS=3 ONLY=gpu THETA_WGPU_CHECKED=1 -- "$s" "$(iters "$s")" plain f32
done

if [ "${THETA_BENCH_QUICK:-0}" != 1 ]; then
  say "the small flop on the GPU: speed, sums sync and peak RSS (unchecked and checked; f32 and low_memory)"
  bench flop_plain_f32 REPEATS=1 ONLY=gpu -- flop 20 plain f32
  bench flop_plain_li REPEATS=1 ONLY=gpu -- flop 20 plain li
  bench flop_plain_f32_checked REPEATS=1 ONLY=gpu THETA_WGPU_CHECKED=1 -- flop 20 plain f32
fi

say "per-thread baseline: the CPU on one thread (the container's few vCPUs are a weak CPU baseline)"
bench "river_plain_f32_cpu1" REPEATS=3 ONLY=cpu RAYON_NUM_THREADS=1 -- river "$(iters river)" plain f32
bench "turn_plain_f32_cpu1" REPEATS=1 ONLY=cpu RAYON_NUM_THREADS=1 -- turn "$(iters turn)" plain f32

# theta itself: the end-to-end solve with device gpu vs cpu, and theta tune. Needs a ~10-minute build.
if [ "${THETA_BENCH_TUNE:-1}" = 1 ] && [ "$(left)" -gt 1200 ]; then
  say "build: theta (theta-cli --features gpu-wgpu) for the end-to-end solve and theta tune"
  t0=$(date +%s)
  if cargo build --release --locked -p theta-cli --features gpu-wgpu 2>&1 | tail -3; then
    echo "build_seconds_theta: $(( $(date +%s) - t0 ))" >> "$OUT/machine.txt"
    THETA_BIN=$CARGO_TARGET_DIR/release/theta
    args='{"board":"Kh7d2c5s9h","pot":100,"stack":200,"oop_range":"22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+","ip_range":"33+,A5s+,KTs+,QJs,AJo+,KQo","bets":{"river":{"bet":"33,75","raise":"100"}},"max_iterations":500,"accuracy":0.05,"cache":false}'
    for d in cpu gpu; do
      say "postflop_solve device $d"
      THETA_TUNE=off "$THETA_BIN" --json call postflop_solve "$(echo "$args" | jq -c --arg d $d '. + {device: $d}')" \
        > "$OUT/raw/solve_$d.json" 2> "$OUT/raw/solve_$d.err" || true
      jq -c '{device: .run.device, kernel: .run.gpu_kernel, note: (.run.gpu_kernel_note // .run.device_note), exploitability_pct, game_value, iterations, run}' \
        "$OUT/raw/solve_$d.json" 2>/dev/null | cut -c1-400 || true
    done
    if [ "$(left)" -gt 300 ]; then
      say "theta tune (default profile, not saved)"
      timeout "$(( $(left) - 240 ))" "$THETA_BIN" --json tune --no-save > "$OUT/raw/tune.json" 2> "$OUT/raw/tune.err" || true
    fi
  fi
else
  say "skipping theta-cli and theta tune (THETA_BENCH_TUNE=0 or under 20 minutes left)"
fi

# The summary table and the README.
{
  echo "theta GPU benchmark: $GPU_NAME, $(nproc) vCPU, commit $(git -C "$THETA" rev-parse --short=12 HEAD)"
  echo "postflop, no ante; dead money in the pot (1000 chips; river_polar 100). ms per iteration, medians of 3."
  printf '%-28s %6s %10s %10s %8s %10s %10s %9s %8s %s\n' label iters cpu_ms gpu_ms cpu/gpu gain_cpu% gain_gpu% sync_ms rss_mb note
  jq -r '[.label, .iterations, (.cpu_ms_per_iter // "-"), (.gpu_ms_per_iter // "-"), (.cpu_over_gpu // "-"),
          (.gain_cpu_pct // "-"), (.gain_gpu_pct // "-"), (.gpu_sync_ms // "-"), (.peak_rss_mb // "-"), (.error | .[0:60])] | @tsv' "$OUT/raw/results.jsonl" 2>/dev/null \
    | awk -F'\t' '{ printf "%-28s %6s %10s %10s %8s %10s %10s %9s %8s %s\n", $1, $2, $3, $4, $5, $6, $7, $8, $9, $10 }'
  echo "kernel tests: exit $TESTS_RC ($(grep -c '^test .* ok$' "$OUT/raw/tests.txt" || true) ok, $(grep -c '^test .* FAILED$' "$OUT/raw/tests.txt" || true) failed)"
} > "$OUT/summary.txt"
cp "$OUT/summary.txt" "$STATE/summary.txt"

cat > "$OUT/README.md" <<EOF
# Real-GPU measurement of the wgpu kernel: $GPU_NAME ($(date -u +%Y-%m-%d))

Made by \`scripts/gpu-cloud/bench_gpu.sh\` (the plan of results/gpu_xplat_2026-12-19/README.md) on a rented
container; machine, driver and Vulkan adapter in \`machine.txt\`, \`raw/nvidia-smi.txt\`, \`raw/vulkaninfo.txt\`.

**Ante structure**: none; every spot is postflop, no ante; the dead money is in the pot (1000 chips; river_polar 100).

Settings: \`wgpu_bench SPOT ITERATIONS PAYOFF STORAGE\`, release build with \`--features gpu-wgpu\`,
\`WGPU_BACKEND=$WGPU_BACKEND\`; CPU = theta's fast DCFR kernel on all $(nproc) vCPU (rayon) unless the label ends in
\`cpu1\` (one thread); GPU = \`gpu_wgpu::WgpuSolver\` (unchecked shader, best cut), first iteration excluded as
warm-up, build time (flattening + pipeline) reported separately; medians of 3 runs per side. \`nb1\`: one set of sweep
rows (\`THETA_GPU_SUBTREE_NB=1\`) instead of two. \`checked\`: wgpu's bounds-checked shader (\`THETA_WGPU_CHECKED=1\`).
sync_ms: \`sync_strategy_sums\`, median of 5; rss_mb: the process's peak RSS (the GPU's own memory is not in it on a
discrete GPU). flop: Kh7d2c, one 75 % bet per street, cap 1, stack 3500, GPU only, one run. Spots: gpu_bench's (river = river_srp Kh7d2c5s9h, river_polar
KcQd7h4s2c, river_big, river_wide 1081 x 1081, turn Kh7d2c5s); icm = 50/30/20 with a third stack of 2000;
li = low_memory (DCFR+ last iterate, no sums). Raw output per run in \`raw/<label>.txt\`, all results in
\`raw/results.jsonl\`; the kernel's tests in \`raw/tests.txt\`; theta tune (if it ran) in \`raw/tune.json\`.

\`\`\`
$(cat "$OUT/summary.txt")
\`\`\`
EOF
say "finished in $(( ($(date +%s) - START) / 60 )) min"
