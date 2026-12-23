#!/usr/bin/env bash
# Theta's one-command setup checked on a clean rented GPU machine, run INSIDE the pod (scripts/gpu-cloud/README.md,
# "The setup check"): the bare ubuntu:24.04 image runpod.sh uses, the public mirror cloned at THETA_COMMIT by the start
# command, then exactly what a user runs, `scripts/setup.sh --yes` (Rust, the Vulkan loader, the NVIDIA user-space
# libraries of the host driver / the ICD, the gpu-cubecl feature, the build, the tuned build, the adapter check), then
# `theta tune --quick` and a tiny `postflop_solve` with `device: "gpu_only"` (the GPU or an error, never a silent CPU
# fallback). Writes results/gpu_cloud_<date>_setup_check/ and prints it as a base64 tarball between the same markers
# as bench_gpu.sh, so `runpod.sh run --script scripts/gpu-cloud/setup_check.sh` fetches it and terminates the pod.
#
#   runpod.sh run --gpu "NVIDIA GeForce RTX 4090" --cloud community --minutes 40 \
#       --script scripts/gpu-cloud/setup_check.sh --commit SHA --yes
#
# Environment: THETA_CHECK_DATE (the results folder's date, default today UTC), THETA_BENCH_MINUTES (hard limit for all the work, default 45), THETA_IDLE_MINUTES (after printing,
# default 10; 2 after a failure), THETA_SETUP_ARGS (default "--yes", what the user types; CI adds --gpu --portable to
# check this script on a software adapter quickly). Fail fast: when setup.sh fails, nothing else runs and the results print at once.
# No ante anywhere: the check solve is a postflop river spot, no ante; the dead money is in the pot.
set -uo pipefail

MINUTES=${THETA_BENCH_MINUTES:-45}
IDLE=${THETA_IDLE_MINUTES:-10}
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
# The same state folder as bench_gpu.sh, so runpod.sh fetch (exec fallback) finds done / summary.txt here too.
STATE=/root/theta-bench
mkdir -p "$STATE"
T_START=$(date +%s)
say() { echo "[check $(date -u +%H:%M:%S) +$(( $(date +%s) - T_START ))s] $*"; }

# THETA_CHECK_DATE: the folder's date when the caller fixed it (CI: at job start, so a run across UTC midnight
# writes the folder its checks read), else today (UTC).
OUT="$THETA/results/gpu_cloud_${THETA_CHECK_DATE:-$(date -u +%Y-%m-%d)}_setup_check"
mkdir -p "$OUT/raw"
FAILED=0

finish() { # pack, print, idle, exit
  local tgz sum
  echo "exit: $1" >> "$OUT/summary.txt"
  tgz="$STATE/$(basename "$OUT").tgz"
  tar -C "$(dirname "$OUT")" -czf "$tgz" "$(basename "$OUT")"
  sum=$(sha256sum "$tgz" | cut -d' ' -f1)
  echo "$tgz" > "$STATE/done"; cp "$OUT/summary.txt" "$STATE/summary.txt"
  echo; cat "$OUT/summary.txt"; echo
  echo "=====THETA-RESULTS-BEGIN $(basename "$tgz") sha256=$sum====="
  base64 -w 0 "$tgz" | fold -w 1000
  echo
  echo "=====THETA-RESULTS-END====="
  echo
  [ "$FAILED" = 1 ] && [ "$IDLE" -gt 2 ] && IDLE=2
  say "done; waiting ${IDLE} min for the logs to be read, then exiting (the pod terminates on exit)"
  sleep "$((IDLE * 60))"
  exit 0
}

left() { echo $(( MINUTES * 60 - ($(date +%s) - T_START) )); }

{
  echo "date_utc: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "theta_commit: $(git -C "$THETA" rev-parse HEAD 2>/dev/null || echo unknown)"
  echo "image: ${THETA_POD_IMAGE:-ubuntu:24.04 (runpod.sh default)}"
  echo "nvidia_driver_capabilities: ${NVIDIA_DRIVER_CAPABILITIES:-unset}"
  echo "runpod_pod_id: ${RUNPOD_POD_ID:-n/a}"
  echo "cpus: $(nproc)"
  echo "cpu_model: $(grep -m1 'model name' /proc/cpuinfo | sed 's/.*: //')"
  echo "memory: $(awk '/MemTotal/ {printf "%d GB total", $2 / 1048576}' /proc/meminfo)"
  echo "kernel: $(uname -r)"
  echo "os: $(. /etc/os-release && echo "$PRETTY_NAME")"
  echo "nvidia_smi: $(nvidia-smi --query-gpu=name,driver_version,memory.total --format=csv,noheader 2>/dev/null | head -1 || echo none)"
} > "$OUT/machine.txt"
cat "$OUT/machine.txt"
# What the bare image has before setup: so the summary can say what setup itself added.
{
  echo "== before setup.sh"
  for c in cargo rustc cc gcc vulkaninfo python3 jq; do printf '%-11s %s\n' "$c" "$(command -v $c || echo missing)"; done
  echo "== ICD files"; ls -l /usr/share/vulkan/icd.d /etc/vulkan/icd.d 2>&1
  echo "== NVIDIA libraries the runtime mounted"; ldconfig -p 2>/dev/null | grep -iE 'nvidia|libcuda' | sed 's/ (.*=>/ =>/'
} > "$OUT/raw/before.txt" 2>&1
dpkg-query -W -f='${Package}\n' 2>/dev/null | sort > "$STATE/pkgs_before"

# 1. The one command, as a user runs it, every line stamped with the seconds since it started (for the step times).
SETUP_ARGS=${THETA_SETUP_ARGS:---yes}
say "scripts/setup.sh $SETUP_ARGS (hard limit $(( $(left) / 60 - 3 )) min)"
cd "$THETA" || exit 1
t0=$(date +%s)
timeout --kill-after=30 "$(( $(left) - 180 ))" scripts/setup.sh $SETUP_ARGS < /dev/null 2>&1 \
  | while IFS= read -r line; do printf '+%04d %s\n' "$(( $(date +%s) - t0 ))" "$line"; done | tee "$OUT/raw/setup.txt"
SETUP_RC=${PIPESTATUS[0]}
SETUP_S=$(( $(date +%s) - t0 ))
say "setup.sh exit $SETUP_RC after ${SETUP_S}s"
dpkg-query -W -f='${Package}\n' 2>/dev/null | sort > "$STATE/pkgs_after"
comm -13 "$STATE/pkgs_before" "$STATE/pkgs_after" > "$OUT/raw/apt_packages_added.txt"
{
  echo "== after setup.sh"
  for c in cargo rustc cc vulkaninfo; do printf '%-11s %s\n' "$c" "$(command -v $c || ls "$HOME/.cargo/bin/$c" 2>/dev/null || echo missing)"; done
  echo "== ICD files"; ls -l /usr/share/vulkan/icd.d /etc/vulkan/icd.d 2>&1; cat /usr/share/vulkan/icd.d/nvidia_icd*.json 2>/dev/null
  echo "== vulkaninfo --summary (loader errors shown)"; VK_LOADER_DEBUG=error vulkaninfo --summary 2>&1 | head -80
  echo "== libGLX_nvidia's links"; ldd "$(ldconfig -p | sed -n 's/.*libGLX_nvidia.so.0 .*=> //p' | head -1)" 2>&1
  echo "== disk"; df -h / 2>&1; du -sh "$THETA/target" "$THETA/target-native" "$HOME/.cargo" "$HOME/.rustup" 2>/dev/null
} > "$OUT/raw/after.txt" 2>&1

# The step times: the stamp of each [setup] line that starts a step, and the gap to the next one.
steps() {
  grep -E '^\+[0-9]{4} \[setup\] (system|build:|rust|running: .*apt-get (update|install)|download |added |NVIDIA|Vulkan loader|C compiler|building|vulkan:)' "$OUT/raw/setup.txt" \
    | awk -v end="$SETUP_S" '{ t[NR] = substr($1, 2) + 0; $1 = ""; l[NR] = substr($0, 2) }
        END { for (i = 1; i <= NR; i++) { nx = (i < NR) ? t[i + 1] : end; printf "%5ds %5ds  %s\n", t[i], nx - t[i], substr(l[i], 1, 150) } }'
}
steps > "$OUT/step_times.txt"
sed -n '/^+[0-9]* theta setup/,$p' "$OUT/raw/setup.txt" | sed 's/^+[0-9]* //' > "$OUT/setup_summary.txt"
BIN=$(sed -n 's/^ *programs *\([^ ]*\)\/theta,.*/\1/p' "$OUT/setup_summary.txt" | head -1)

{
  echo "theta setup check: $(nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>/dev/null | head -1), $(nproc) vCPU, commit $(git -C "$THETA" rev-parse --short=12 HEAD)"
  echo "setup.sh $SETUP_ARGS: exit $SETUP_RC in $((SETUP_S / 60))m$((SETUP_S % 60))s (on a bare ubuntu:24.04 + git, curl)"
  echo "apt packages added: $(wc -l < "$OUT/raw/apt_packages_added.txt")"
  echo "step times (start, duration, step):"
  sed 's/^/  /' "$OUT/step_times.txt"
  echo "setup's own summary:"
  sed 's/^/  /' "$OUT/setup_summary.txt"
} > "$OUT/summary.txt"

if [ "$SETUP_RC" != 0 ] || [ -z "$BIN" ] || [ ! -x "$BIN/theta" ]; then
  FAILED=1
  say "FAILED: setup.sh exit $SETUP_RC${BIN:+, binaries in $BIN}; stopping here"
  echo "result: SETUP FAILED (exit $SETUP_RC; raw/setup.txt)" >> "$OUT/summary.txt"
  finish "$SETUP_RC"
fi

# jq for this script's own summaries: installed only now, so setup.sh saw the bare image.
apt-get install -y -qq jq >/dev/null 2>&1 || say "could not install jq (summaries below are raw)"

# 2. theta tune --quick: the profile the first solve would run (saved, as for a user).
say "theta tune --quick"
t0=$(date +%s)
timeout 300 "$BIN/theta" --json tune --quick > "$OUT/raw/tune.json" 2> "$OUT/raw/tune.err"; TUNE_RC=$?
TUNE_S=$(( $(date +%s) - t0 ))
tune_line=$(jq -c '{seconds, gpu_path: .fingerprint.gpu_path, gpu_adapter: .fingerprint.gpu_adapter,
    holdout: [.device_holdout.spots[]? | "\(.class): \(.fastest)"]}' "$OUT/raw/tune.json" 2>/dev/null | cut -c1-400)
say "tune exit $TUNE_RC in ${TUNE_S}s ${tune_line}"

# 3. A tiny postflop solve that must run on the GPU (gpu_only: the GPU or an error), plus the same on the CPU.
args='{"board":"Kh7d2c5s9h","pot":100,"stack":200,"oop_range":"22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+","ip_range":"33+,A5s+,KTs+,QJs,AJo+,KQo","bets":{"river":{"bet":"33,75","raise":"100"}},"max_iterations":300,"accuracy":0.1,"cache":false}'
for d in gpu_only cpu; do
  say "postflop_solve device $d"
  t0=$(date +%s%N)
  THETA_TUNE=off timeout 300 "$BIN/theta" --json call postflop_solve "$(echo "$args" | jq -c --arg d $d '. + {device: $d}')" \
    > "$OUT/raw/solve_$d.json" 2> "$OUT/raw/solve_$d.err"; rc=$?
  ms=$(( ($(date +%s%N) - t0) / 1000000 ))
  jq -c --arg rc "$rc" --arg ms "$ms" '{exit: $rc, wall_ms: $ms, device: .run.device, kernel: .run.gpu_kernel,
      note: (.run.gpu_kernel_note // .run.device_note), exploitability_pct, game_value, iterations}' \
    "$OUT/raw/solve_$d.json" 2>/dev/null > "$OUT/raw/solve_$d.line" || echo "{\"exit\":\"$rc\",\"error\":\"$(head -c 200 "$OUT/raw/solve_$d.err" | tr -d '"\n')\"}" > "$OUT/raw/solve_$d.line"
  cat "$OUT/raw/solve_$d.line"
done
GPU_DEV=$(jq -r '.device // empty' "$OUT/raw/solve_gpu_only.line" 2>/dev/null)

{
  echo "theta tune --quick: exit $TUNE_RC in ${TUNE_S}s ${tune_line}"
  echo "solve gpu_only: $(cat "$OUT/raw/solve_gpu_only.line")"
  echo "solve cpu:      $(cat "$OUT/raw/solve_cpu.line")"
  if [ "$GPU_DEV" = gpu ] && [ "$TUNE_RC" = 0 ]; then echo "result: OK, setup end to end and the GPU path works"
  else FAILED=1; echo "result: GPU PATH NOT PROVEN (gpu_only device: ${GPU_DEV:-none}, tune exit $TUNE_RC)"; fi
  echo "total: $(( ($(date +%s) - T_START) / 60 )) min in the pod after the clone"
} >> "$OUT/summary.txt"
finish 0
