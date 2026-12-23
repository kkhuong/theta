#!/usr/bin/env bash
# In-pod script of a leaf-net data pod (runpod.sh launch --script scripts/gpu-cloud/datagen_pod.sh --hf-secret NAME).
# Step 1, always first: the secret check (`--check-secret`; THETA_DATAGEN_CHECK_ONLY=1 stops after it). It proves the
# Runpod Secret reached the pod: HF_TOKEN set, not the unexpanded {{ RUNPOD_SECRET_... }} text, starting with hf_;
# Hugging Face whoami-v2 (the account name and the token's scoped repos only), a read of the dataset's file list, and
# (THETA_DATAGEN_WRITE_PROBE=1) a write probe: the preupload step of a commit, which commits nothing. Only PASS / FAIL
# lines; the token goes to curl on its standard input (a config, never argv), is never printed, and stays in this
# pod. The Runpod account key never comes here.
# Step 2: build theta and run `theta datagen worker` (THETA_DATAGEN_MIX, _BLOCK (1), _SLOT, _OF, _MACHINE, _DEVICE,
# _MAX_SPOTS); it uploads only with THETA_DATAGEN_UPLOAD=1, otherwise a dry run into /root/out/datagen-dry.
#
#   bash scripts/gpu-cloud/datagen_pod.sh --check-secret     (the check alone; also how to test it by hand)
set -uo pipefail

HF_ENDPOINT=${HF_ENDPOINT:-https://huggingface.co}
HF_DATASET=${HF_DATASET:-}
EXPECT=${THETA_DATAGEN_EXPECT_REPO:-$HF_DATASET}
FAILS=0
pass() { echo "PASS $*"; }
fail() { echo "FAIL $*"; FAILS=$((FAILS + 1)); }

# hf GET|POST PATH [BODY]: the response body on stdout, the HTTP status as the last line; the token on stdin only.
hf() {
  local method=$1 path=$2 body=${3:-}
  {
    printf 'url = "%s%s"\nrequest = "%s"\nsilent\nmax-time = 60\n' "$HF_ENDPOINT" "$path" "$method"
    printf 'header = "Authorization: Bearer %s"\n' "$HF_TOKEN"
    printf 'write-out = "\\n%%{http_code}"\n'
    if [ -n "$body" ]; then printf 'header = "Content-Type: application/json"\ndata = "%s"\n' "$(printf '%s' "$body" | sed 's/\\/\\\\/g; s/"/\\"/g')"; fi
  } | curl -q --config - 2>/dev/null || echo "000"
}

check_secret() {
  local tok=${HF_TOKEN:-}
  if [ -z "$tok" ]; then fail "HF_TOKEN: empty or unset (pod env HF_TOKEN={{ RUNPOD_SECRET_<name> }}, and the secret must exist)"; return; fi
  case $tok in
    *RUNPOD_SECRET*|*'{{'*) fail "HF_TOKEN: still the unexpanded Runpod placeholder (no secret of that name)"; return ;;
    hf_*) ;;
    *) fail "HF_TOKEN: does not start with hf_"; return ;;
  esac
  case $tok in *[!A-Za-z0-9_-]*) fail "HF_TOKEN: unexpected characters"; return ;; esac
  pass "HF_TOKEN: set, expanded, starts with hf_ (${#tok} characters)"
  case $HF_DATASET in */*) ;; *) fail "HF_DATASET: owner/name, got '${HF_DATASET}'"; return ;; esac
  command -v jq >/dev/null || { apt-get install -y -qq jq >/dev/null 2>&1 || true; }
  local out code body
  out=$(hf GET /api/whoami-v2); code=${out##*$'\n'}; body=${out%$'\n'*}
  if [ "$code" = 200 ]; then
    local name scoped
    name=$(printf '%s' "$body" | jq -r '.name // "?"' 2>/dev/null)
    scoped=$(printf '%s' "$body" | jq -r '[.auth.accessToken.fineGrained.scoped[]? | "\(.entity.type) \(.entity.name) [\(.permissions | join(", "))]"] | join("; ")' 2>/dev/null)
    pass "whoami: account ${name}; scoped to ${scoped:-(not a fine-grained token)}"
    case "; $scoped" in *"dataset $EXPECT "*) pass "scope: includes dataset $EXPECT" ;; *) fail "scope: dataset $EXPECT not among the token's repos" ;; esac
  else
    fail "whoami: HTTP $code"
  fi
  out=$(hf GET "/api/datasets/$HF_DATASET/tree/main"); code=${out##*$'\n'}; body=${out%$'\n'*}
  if [ "$code" = 200 ]; then pass "read: $HF_DATASET lists $(printf '%s' "$body" | jq 'length' 2>/dev/null) top-level entries"; else fail "read: $HF_DATASET file list: HTTP $code"; fi
  # The dataset must be private (owner decision: training data stays private until published on purpose).
  out=$(hf GET "/api/datasets/$HF_DATASET"); code=${out##*$'\n'}; body=${out%$'\n'*}
  if [ "$code" = 200 ]; then
    case $(printf '%s' "$body" | jq -r '.private' 2>/dev/null) in
      true) pass "private: $HF_DATASET is a private dataset" ;;
      *) if [ "${THETA_DATAGEN_ALLOW_PUBLIC:-0}" = 1 ]; then pass "private: $HF_DATASET is PUBLIC (allowed by THETA_DATAGEN_ALLOW_PUBLIC=1)"; else fail "private: $HF_DATASET is not private (make it private, or THETA_DATAGEN_ALLOW_PUBLIC=1 on purpose)"; fi ;;
    esac
  else
    fail "private: dataset info: HTTP $code"
  fi
  if [ "${THETA_DATAGEN_WRITE_PROBE:-0}" = 1 ]; then
    out=$(hf POST "/api/datasets/$HF_DATASET/preupload/main" '{"files":[{"path":"control/write-probe.txt","size":5,"sample":"cHJvYmU="}]}'); code=${out##*$'\n'}
    if [ "$code" = 200 ]; then pass "write probe: preupload accepted; nothing committed"; else fail "write probe: HTTP $code"; fi
  fi
}

# Step 1b, guards before any build or spend: low memory (MemAvailable under THETA_DATAGEN_MIN_MEM_GB, default 8: a
# flop solve of a wide spot needs several GB, and an out-of-memory kill loses the open shard) stops the pod with exit
# 10; the worker gets --stop-at (this pod's minutes from THETA_BENCH_MINUTES, less 3) so it closes and uploads its
# partial shard before runpod.sh's hard stop (timeout, terminateOnExit, watchdog) ends the pod.
# THETA_DATAGEN_PLAN_ONLY=1 prints the plan and stops (tests; THETA_DATAGEN_MEMINFO overrides /proc/meminfo).
STOP=()
if [ "${1:-}" != --check-secret ]; then
  MIN_MEM_GB=${THETA_DATAGEN_MIN_MEM_GB:-8}
  mem_kb=$(awk '/^MemAvailable:/ { print $2 }' "${THETA_DATAGEN_MEMINFO:-/proc/meminfo}" 2>/dev/null)
  case ${mem_kb:-} in
    ''|*[!0-9]*) echo "FAIL memory guard: MemAvailable unreadable; stopping"; exit 10 ;;
  esac
  if [ "$mem_kb" -lt $((MIN_MEM_GB * 1024 * 1024)) ]; then
    echo "FAIL memory guard: MemAvailable $((mem_kb / 1024)) MB is under THETA_DATAGEN_MIN_MEM_GB=$MIN_MEM_GB GB; stopping"; exit 10
  fi
  echo "PASS memory guard: MemAvailable $((mem_kb / 1024)) MB"
  case ${THETA_BENCH_MINUTES:-} in
    ''|*[!0-9]*) ;;
    *) [ "$THETA_BENCH_MINUTES" -gt 3 ] && STOP=(--stop-at "$(( $(date +%s) + (THETA_BENCH_MINUTES - 3) * 60 ))") ;;
  esac
  if [ "${THETA_DATAGEN_PLAN_ONLY:-0}" = 1 ]; then echo "PLAN stop-at: ${STOP[1]:-none}"; exit 0; fi
fi

check_secret
if [ "$FAILS" -gt 0 ]; then echo "THETA-DATAGEN-SECRET FAIL"; exit 6; fi
echo "THETA-DATAGEN-SECRET PASS"
[ "${1:-}" = --check-secret ] && exit 0
[ "${THETA_DATAGEN_CHECK_ONLY:-0}" = 1 ] && exit 0

# Step 2: build and run the worker.
THETA=${THETA_DIR:-/opt/theta}
cd "$THETA" || { echo "no theta checkout at $THETA"; exit 7; }
if ! command -v cargo >/dev/null; then
  apt-get install -y -qq build-essential pkg-config >/dev/null 2>&1
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable >/dev/null 2>&1
  . "$HOME/.cargo/env"
fi
FEATURES=""
[ "${THETA_DATAGEN_DEVICE:-cpu}" = gpu ] && FEATURES="--features gpu-cubecl-cuda"
RUSTFLAGS="-C target-cpu=x86-64-v3" cargo build --release --locked -p theta-cli $FEATURES 2>&1 | tail -3
# GPU health check: a GPU pod whose GPU is not usable stops here (no paying GPU prices for CPU work).
if [ -n "${RUNPOD_GPU_COUNT:-}" ] && [ "${RUNPOD_GPU_COUNT:-0}" != 0 ] || command -v nvidia-smi >/dev/null 2>&1; then
  if ! nvidia-smi -L >/dev/null 2>&1; then
    echo "FAIL gpu health: nvidia-smi sees no GPU on a GPU pod; stopping"; exit 9
  fi
  if [ "${THETA_DATAGEN_DEVICE:-cpu}" = cpu ]; then
    echo "FAIL gpu health: a GPU pod asked to solve on the CPU (data solves are CPU only for now): use a CPU pod; stopping"; exit 9
  fi
  target/release/theta datagen gpu-check || { echo "FAIL gpu health: the flop solver cannot use the GPU; stopping"; exit 9; }
fi
TARGET=(--dry-run /root/out/datagen-dry)
[ "${THETA_DATAGEN_UPLOAD:-0}" = 1 ] && TARGET=(--hub)
MAX=()
[ -n "${THETA_DATAGEN_MAX_SPOTS:-}" ] && MAX=(--max-spots "$THETA_DATAGEN_MAX_SPOTS")
THETA_GIT_SHA=$(git rev-parse HEAD) exec target/release/theta datagen worker \
  --mix "${THETA_DATAGEN_MIX:?THETA_DATAGEN_MIX}" --block "${THETA_DATAGEN_BLOCK:-1}" --slot "${THETA_DATAGEN_SLOT:-0}" --of "${THETA_DATAGEN_OF:-1}" \
  --work /root/datagen --machine "${THETA_DATAGEN_MACHINE:-runpod}" --device "${THETA_DATAGEN_DEVICE:-cpu}" "${TARGET[@]}" "${MAX[@]}" "${STOP[@]}"
