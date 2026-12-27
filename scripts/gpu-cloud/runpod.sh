#!/usr/bin/env bash
# theta's rented-GPU benchmark sessions on Runpod (scripts/gpu-cloud/README.md). Budget: the owner's $30 in all
# (THETA_GPU_BUDGET), measured on the account itself (THETA_GPU_DEPOSITED minus the current balance), the cost shown
# before every launch, every pod terminated at the end and capped by three independent stops.
#
#   runpod.sh price     [--gpu G] [--cloud C]            $/h and stock (GraphQL + the v2 catalog)
#   runpod.sh gone POD                                   confirms a pod is gone (404) and shows its billed cost
#   runpod.sh balance                                    account balance, spend rate, spent (account) vs the budget
#   runpod.sh launch    [--gpu G] [--cloud C] [--minutes N] [--commit SHA] [--quick] [--script S] [--code] [--retries N] [--yes] [--dry-run]
#   runpod.sh status    [POD]                            theta-bench-* pods (or one)
#   runpod.sh logs      POD [--follow]                   the container's log (v2 SSE stream)
#   runpod.sh fetch     POD                              results from the pod's log into results/gpu_cloud_<date>_<gpu>/
#   runpod.sh terminate POD [--dry-run]                  copy and verify the results, terminate (not stop), record the
#                                                        cost; refuses without the results (--discard-results)
#   runpod.sh cleanup   [--dry-run]                      terminate every pod named theta-bench-*
#   runpod.sh run       [launch options] --yes           launch, follow, fetch, ALWAYS terminate (trap), report the cost
#   runpod.sh fetch-from-text FILE                       decode a saved / pasted log (console) into results/
#   runpod.sh ledger-add --gpu G --cloud C --minutes N --cost USD [--pod ID] [--note TEXT]   a console session's cost
#   runpod.sh start-command [--commit SHA] [--script S]  the pod start command (for the web console)
#   runpod.sh ssh       POD                              the `ssh` command of a pod launched with --ssh (direct, 22/tcp)
#
# --cpu FLAVOR [--vcpu N]: a CPU pod instead of a GPU one (flavors and $/vCPU/h: `price --cpu all`; cpu3c, cpu5c, ...;
# N a power of two, default 8; secure cloud only). --ssh: no script; the pod installs sshd, trusts this Mac's
# public key (~/.ssh/id_ed25519.pub, or THETA_SSH_PUBKEY=FILE: a public key, never a secret) and waits --minutes,
# then exits (terminated); `touch /root/stop` in the pod ends it earlier. Copy work in with rsync over that ssh
# (scripts/gpu-cloud/README.md, "CPU pods over ssh"). The three stops are the same.
# --script: the in-pod script under scripts/gpu-cloud/ (default bench_gpu.sh; setup_check.sh checks the one-command
# setup on the bare image). Every stop, the results block and the ledger are the same for any script.
# --gpu: "NVIDIA L4" (default), "NVIDIA GeForce RTX 4090", "AMD Instinct MI300X OAM" (Vulkan through Mesa RADV,
# untested; only secure cloud, often out of stock), or any id from `price --all`. --cloud: secure (default) | community.
# --minutes: the planned work (default 60); the pod is stopped at minutes+30 whatever happens.
#
# API: Runpod REST v2 (https://api.runpod.io/v2: create, logs, exec, terminate, billing), with the REST v1
# (https://rest.runpod.io/v1) delete as a fallback for terminate; GraphQL (read only) for balance and prices.
# The key: ~/.runpod/key, read into a variable here and handed to curl through a file descriptor (never on a command
# line, in a URL, in output, or in the pod). --dry-run prints each request with the key redacted and sends nothing.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
LEDGER="$THETA/results/gpu_cloud/ledger.tsv"
BUDGET=${THETA_GPU_BUDGET:-30}
# Everything ever deposited on the Runpod account (USD). Spent = deposited - current balance: the account's own
# figure, whichever checkout or branch ran the pods (the ledger sees only rows merged into this checkout). Raise it
# with every top-up, or the guard undercounts by the difference.
DEPOSITED=${THETA_GPU_DEPOSITED:-30}
V2=https://api.runpod.io/v2
V1=https://rest.runpod.io/v1
GQL=https://api.runpod.io/graphql
MIRROR=https://github.com/kkhuong/theta
IMAGE=${THETA_POD_IMAGE:-ubuntu:24.04}
DISK=${THETA_POD_DISK:-40}
PREFIX=theta-bench

die() { echo "runpod.sh: $*" >&2; exit 1; }
note() { echo "runpod.sh: $*" >&2; }

SCRIPT=scripts/gpu-cloud/bench_gpu.sh
GPU="NVIDIA L4"; CLOUD=secure; MINUTES=60; COMMIT=""; YES=0; DRY=0; QUICK=0; FOLLOW=0; ALL=0
COST=""; POD_ARG=""; NOTE=""; FILE=""; CPU=""; VCPU=8; SSH=0; RETRIES=2; CODE=0; PATCH_B64=${THETA_PATCH_B64:-}; [ -z "$PATCH_B64" ] && [ -r "${THETA_PATCH_B64_FILE:-}" ] && PATCH_B64=$(tr -d "\n" < "$THETA_PATCH_B64_FILE"); PATCH_FILE=""; BUNDLE=""
# Results (2026-12-21: paid results are never lost): an ssh box's job writes under RESULTS; it is copied to the Mac
# every SYNC seconds and once more, by checksum, before terminate, which refuses without that copy.
RESULTS=/root/out; SYNC=${THETA_SYNC_SECS:-120}; DISCARD=0; PRIVATE=0; NOJOB=0; FETCHED=""
# Leaf-net data pods (--script scripts/gpu-cloud/datagen_pod.sh): the Runpod Secret holding the Hugging Face token
# reaches the pod only as the env placeholder HF_TOKEN={{ RUNPOD_SECRET_<name> }} (Runpod fills it in; the value never
# passes through here). --hf-secret NAME (default HF_TOKEN for datagen pods, none otherwise); THETA_HF_DATASET the
# dataset (default kkhuong/theta); every THETA_DATAGEN_* variable of this shell is passed to the pod.
HF_SECRET=${THETA_HF_SECRET:-}; HF_DATASET_POD=${THETA_HF_DATASET:-kkhuong/theta}

KEY=""
load_key() {
  [ -n "$KEY" ] && return 0
  [ -r "$HOME/.runpod/key" ] || die "no key at ~/.runpod/key"
  KEY=$(tr -d ' \n\r' < "$HOME/.runpod/key")
  [ -n "$KEY" ] || die "$HOME/.runpod/key is empty"
}

# api METHOD URL [JSON-BODY]: the response body on stdout; non-2xx fails with the status and body on stderr.
api() {
  local method=$1 url=$2 body=${3:-} out code
  if [ "$DRY" = 1 ]; then
    {
      echo "--- dry run: $method $url"
      echo "Authorization: Bearer <redacted>"
      [ -n "$body" ] && { echo "Content-Type: application/json"; echo "$body" | jq .; }
    } >&2
    return 0
  fi
  load_key
  out=$(mktemp)
  # The key reaches curl as a config file on a file descriptor: not in argv (ps), not in the environment.
  if [ -n "$body" ]; then
    code=$(curl -sS -m 60 -o "$out" -w '%{http_code}' -X "$method" -K <(printf 'header = "Authorization: Bearer %s"\n' "$KEY") \
      -H 'Content-Type: application/json' --data-binary @<(printf %s "$body") "$url") || { rm -f "$out"; return 1; }
  else
    code=$(curl -sS -m 60 -o "$out" -w '%{http_code}' -X "$method" -K <(printf 'header = "Authorization: Bearer %s"\n' "$KEY") \
      "$url") || { rm -f "$out"; return 1; }
  fi
  if [ "${code:0:1}" != 2 ]; then
    echo "HTTP $code from $method $url: $(head -c 600 "$out")" >&2
    rm -f "$out"
    return 1
  fi
  cat "$out"; rm -f "$out"
}

gql() { # QUERY (read only)
  api POST "$GQL" "$(jq -cn --arg q "$1" '{query: $q}')"
}

# ---------------------------------------------------------------------------------------------------------------
# Ledger: one row per session, the actual cost (results/gpu_cloud/ledger.tsv, committed: no secrets in it).
ledger_init() {
  mkdir -p "$(dirname "$LEDGER")"
  [ -f "$LEDGER" ] || printf 'date_utc\tpod_id\tgpu\tcloud\tusd_per_hr\tminutes\tcost_usd\tcost_source\tcommit\tnote\n' > "$LEDGER"
}
ledger_total() {
  ledger_init
  awk -F'\t' 'NR > 1 && $7 != "" { s += $7 } END { printf "%.2f\n", s + 0 }' "$LEDGER"
}
ledger_add() { # pod gpu cloud rate minutes cost source commit note
  ledger_init
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$1" "$2" "$3" "$4" "$5" "$6" "$7" "$8" "$9" >> "$LEDGER"
  note "ledger: $1 $2 ${5} min \$$6 ($7); this checkout's ledger now \$$(ledger_total) (the budget is checked on the account: runpod.sh balance)"
}

# The account's balance (USD, a bare number) from GraphQL's clientBalance; fails when it cannot be read.
account_balance() {
  local b
  b=$(DRY=0 gql 'query { myself { clientBalance } }' | jq -r '.data.myself.clientBalance // empty') || return 1
  [[ "$b" =~ ^-?[0-9]+(\.[0-9]+)?$ ]] || return 1
  echo "$b"
}
# Spent on the account: DEPOSITED - balance, never below the ledger's total (a floor in case billing lags).
account_spent() { # BALANCE
  awk -v d="$DEPOSITED" -v b="$1" -v l="$(ledger_total)" 'BEGIN { s = d - b; if (s < l) s = l; printf "%.2f", s }'
}
# Pods launched and not yet terminated (their launch records): the rest of their worst case (minutes + 30 from the
# launch), which the balance has not been charged yet.
live_remaining() {
  local now; now=$(date -u +%s)
  { cat "$THETA"/results/gpu_cloud/.pod-* 2>/dev/null || true; } | awk -F'\t' -v now="$now" '
    NF >= 7 { left = ($5 + 30) * 60 - (now - $7); if (left > 0) s += $4 * left / 3600; next }
    NF >= 5 { s += $4 * ($5 + 30) / 60 }
    END { printf "%.2f", s + 0 }'
}

# ---------------------------------------------------------------------------------------------------------------
cloud_upper() { echo "$CLOUD" | tr 'a-z' 'A-Z'; }
machine() { if [ -n "$CPU" ]; then echo "CPU $CPU x $VCPU vCPU (secure cloud)"; else echo "$GPU ($CLOUD cloud)"; fi; }

# The $/h for GPU on CLOUD: the v2 catalog (which also says whether that cloud has the GPU at all), else GraphQL.
rate() {
  local cat r
  if [ -n "$CPU" ]; then
    cat=$(api GET "$V2/catalog/cpus?include=AVAILABILITY&product=POD") || return 1
    r=$(echo "$cat" | jq -r --arg c "$CPU" --argjson n "$VCPU" '.cpus[] | select(.id == $c) |
      select($n >= .vcpu.min and $n <= .vcpu.max) | .price.securePerVcpu * $n')
    [ -n "$r" ] && [ "$r" != 0 ] && { echo "$r"; return 0; }
    return 1
  fi
  cat=$(api GET "$V2/catalog/gpus?include=AVAILABILITY&product=POD") || return 1
  r=$(echo "$cat" | jq -r --arg g "$GPU" --arg c "$CLOUD" '.gpus[] | select(.id == $g) | if .[$c] then .price[$c] else empty end')
  [ -n "$r" ] && [ "$r" != 0 ] && { echo "$r"; return 0; }
  return 1
}

cmd_price() {
  local q cat
  if [ -n "$CPU" ]; then
    api GET "$V2/catalog/cpus?include=AVAILABILITY&product=POD" | jq -r '
      ["cpu", "name", "stock", "secure $/vCPU/h", "vCPUs", "GB RAM/vCPU"], (.cpus[] |
      [.id, .name, .availability, .price.securePerVcpu, "\(.vcpu.min)-\(.vcpu.max)", .ramGbPerVcpu]) | @tsv' \
      | column -t -s "$(printf '\t')"
    return
  fi
  if [ "$ALL" = 1 ]; then
    api GET "$V2/catalog/gpus?include=AVAILABILITY&product=POD" | jq -r '
      ["gpu", "stock", "community $/h", "secure $/h"], (.gpus[] | select(.id != "unknown") |
      [.id, .availability, (if .community then .price.community else "-" end), (if .secure then .price.secure else "-" end)]) | @tsv' \
      | column -t -s "$(printf '\t')"
    return
  fi
  q=$(printf 'query { gpuTypes(input:{id:"%s"}) { id displayName memoryInGb securePrice communityPrice lowestPrice(input:{gpuCount:1}){ uninterruptablePrice stockStatus } } }' "$GPU")
  gql "$q" | jq -r '.data.gpuTypes[] | "GraphQL: \(.id) (\(.memoryInGb) GB): secure $\(.securePrice)/h, community $\(.communityPrice)/h; lowest $\(.lowestPrice.uninterruptablePrice)/h, stock \(.lowestPrice.stockStatus)"'
  [ "$DRY" = 1 ] && return
  cat=$(api GET "$V2/catalog/gpus?include=AVAILABILITY&product=POD")
  echo "$cat" | jq -r --arg g "$GPU" '.gpus[] | select(.id == $g) |
    "v2 catalog: stock \(.availability); secure \(if .secure then "$\(.price.secure)/h" else "not offered" end), community \(if .community then "$\(.price.community)/h" else "not offered" end); data centers: \([.dataCenters[]? | "\(.id) \(.availability)"] | join(", "))"'
}

cmd_balance() {
  gql 'query { myself { clientBalance currentSpendPerHr } }' | jq -r '.data.myself | "balance $\(.clientBalance), spending now $\(.currentSpendPerHr)/h"'
  [ "$DRY" = 1 ] || api GET "$V2/billing/balance" | jq -r '"v2: balance $\(.balanceAmount) (\(.billingMode))"'
  local b
  if b=$(account_balance); then
    echo "spent (account): \$$(account_spent "$b") of the \$$BUDGET budget (deposited \$$DEPOSITED - balance \$$b)"
  else
    echo "spent (account): unknown (balance unreadable); budget \$$BUDGET"
  fi
  echo "ledger ($LEDGER): \$$(ledger_total) (this checkout's rows only: the per-run log, not the guard)"
}

# The container's command: clone the public mirror at THETA_COMMIT and run SCRIPT (bench_gpu.sh by default).
# The GPU health check every GPU pod runs first (2026-12-21: two community RTX 4090 pods on one host passed
# nvidia-smi but had a dead /dev/nvidia-uvm, cuInit 999, so every CUDA and Vulkan run failed): nvidia-smi, the uvm
# device, then gpu_probe.c (cuInit, a context, a 1 MiB allocation), shipped base64 since an ssh box clones nothing.
# A failure prints THETA-GPU-UNHEALTHY and exits, which terminates the pod (terminateOnExit); launch then marks the
# host bad and retries (wait_health).
health_command() {
  [ -n "$CPU" ] && return 0
  [ "${THETA_GPU_HEALTH:-1}" = 0 ] && return 0
  local b64
  b64=$(base64 < "$HERE/gpu_probe.c" | tr -d '\n')
  printf '%s' "apt-get install -y -qq gcc libc6-dev >/dev/null 2>&1; echo $b64 | base64 -d > /tmp/gpu_probe.c && gcc -O0 -o /tmp/gpu_probe /tmp/gpu_probe.c -ldl && nvidia-smi -L && : 2>/dev/null > /dev/nvidia-uvm && timeout 60 /tmp/gpu_probe && echo THETA-GPU-OK || { echo THETA-GPU-UNHEALTHY; ls -l /dev/nvidia* 2>&1 | head -8; exit 3; }; "
}

# The code (2026-12-21, one-commit download): the pod fetches only THETA_COMMIT of the public mirror (a full
# clone ran at ~8 MB/min on one host and never finished), applies THETA_PATCH_B64 (gzip + base64 of the unpublished
# part, `--code`), and the fetch is the network test: under THETA_MIN_MBPS (default 5) MB/s the pod prints
# THETA-NET SLOW and exits, and launch treats the host as bad (slow network). THETA-POD-READY when all is in place.
code_command() {
  # --bundle (2026-12-23): the code is a tarball sent through the exec API once the pod is healthy (`push_bundle`), for a tree
  # the public mirror does not have and a patch cannot describe; the pod waits for /root/bundle.ok.
  if [ -n "$BUNDLE" ]; then
    printf '%s' 'mkdir -p /opt/theta; rm -f /root/bundle.ok /root/bundle.b64; echo THETA-BUNDLE-WAIT; while [ ! -e /root/bundle.ok ]; do sleep 3; done; echo THETA-POD-READY; '
    return 0
  fi
  [ -n "$COMMIT" ] || return 0
  printf '%s' 'mkdir -p /opt/theta && cd /opt/theta && git init -q && git remote add origin https://github.com/kkhuong/theta && t0=$(date +%s%N) && git fetch -q --depth 1 origin $THETA_COMMIT && git checkout -q FETCH_HEAD || { echo THETA-NET SLOW fetch failed; exit 4; }; ms=$(( ($(date +%s%N) - t0) / 1000000 + 1 )); kb=$(du -sk .git | cut -f1); mbps=$(awk -v k=$kb -v ms=$ms '"'"'BEGIN { printf "%.1f", k / 1024 / (ms / 1000) }'"'"'); if awk -v m=$mbps -v t=${THETA_MIN_MBPS:-5} '"'"'BEGIN { exit !(m < t) }'"'"'; then echo THETA-NET SLOW $mbps MB/s for $kb KB; exit 4; fi; echo THETA-NET OK $mbps MB/s for $kb KB; if [ -n "${THETA_PATCH_B64:-}" ]; then echo $THETA_PATCH_B64 | base64 -d | gunzip | git apply --whitespace=nowarn || { echo THETA-PATCH-FAILED; exit 5; }; fi; echo THETA-POD-READY; cd /; '
}

# The machine record (2026-12-21: the CPU behind a published timing table was never saved): machine_info.sh, shipped
# base64 as the probe is, writes RESULTS/pod_machine.txt before any job and prints it to the log.
machine_command() {
  printf '%s' "echo $(base64 < "$HERE/machine_info.sh" | tr -d '\n') | base64 -d > /root/machine_info.sh; bash /root/machine_info.sh $RESULTS | sed s/^/THETA-MACHINE:/; "
}

inner_command() {
  if [ "$SSH" = 1 ]; then
    # sshd with the public key from the environment, then wait for /root/stop or THETA_BENCH_MINUTES.
    printf '%s' 'export DEBIAN_FRONTEND=noninteractive; apt-get update -qq && apt-get install -y -qq openssh-server rsync ca-certificates curl git >/dev/null && '"$(health_command)$(machine_command)$(code_command)"'mkdir -p /root/.ssh /run/sshd && printf "%s\n" "$PUBLIC_KEY" > /root/.ssh/authorized_keys && chmod 700 /root/.ssh && chmod 600 /root/.ssh/authorized_keys && ssh-keygen -A && /usr/sbin/sshd -o PasswordAuthentication=no && echo THETA-SSH-READY && end=$(( $(date +%s) + THETA_BENCH_MINUTES * 60 )) && while [ ! -e /root/stop ] && [ $(date +%s) -lt $end ]; do sleep 15; done; echo THETA-SSH-DONE'
    return
  fi
  # Without --commit (gpu.yml's runner jobs) /opt/theta is the caller's checkout: kept.
  local clear=""
  [ -n "$COMMIT" ] && clear="rm -rf /opt/theta; "
  printf '%s' 'export DEBIAN_FRONTEND=noninteractive; '"$clear"'apt-get update -qq && apt-get install -y -qq git ca-certificates curl >/dev/null && '"$(health_command)$(machine_command)$(code_command)"'exec bash /opt/theta/'"$SCRIPT"
}
start_command() { printf 'bash -c "%s"' "$(inner_command)"; }

# The mirror's last 100 commits as "tree commit", over git (cloud sessions: GitHub's API is closed to them).
mirror_trees() {
  local d; d=$(mktemp -d) && git init -q --bare "$d" \
    && git -C "$d" fetch -q --depth 100 --filter=tree:0 "$MIRROR" main && git -C "$d" log --format='%T %H' FETCH_HEAD
  local rc=$?; rm -rf "$d"; return $rc
}

mirror_head() { git ls-remote "$MIRROR" refs/heads/main 2>/dev/null | cut -f1; }

pod_body() { # name stop_at
  local inner pub=""
  inner=$(inner_command)
  if [ "$SSH" = 1 ]; then
    local pf=${THETA_SSH_PUBKEY:-$HOME/.ssh/id_ed25519.pub}
    [ -r "$pf" ] || die "--ssh: no public key at $pf (THETA_SSH_PUBKEY=FILE)"
    case $pf in *.pub) ;; *) die "--ssh: THETA_SSH_PUBKEY must name a .pub file (a public key)" ;; esac
    pub=$(head -1 "$pf" | awk '{ print $1 " " $2 }')  # type and key only: no comment (often an e-mail address)
    case $pub in ssh-*|ecdsa-*) ;; *) die "--ssh: $pf does not look like a public key" ;; esac
  fi
  jq -cn --arg name "$1" --arg image "$IMAGE" --arg gpu "$GPU" --arg cloud "$(cloud_upper)" --argjson disk "$DISK" \
    --arg commit "$COMMIT" --arg minutes "$MINUTES" --arg quick "$QUICK" --arg stop "$2" --arg inner "$inner" \
    --arg cpu "$CPU" --argjson vcpu "$VCPU" --arg pub "$pub" --arg dev "${THETA_BENCH_DEV:-0}" --arg skip "${THETA_BENCH_SKIP_MAIN:-0}" \
    --arg mbps "${THETA_MIN_MBPS:-5}" --rawfile patch <(printf %s "$PATCH_B64") \
    --arg hfsecret "$HF_SECRET" --arg hfds "$HF_DATASET_POD" --arg usdhr "${POD_RATE:-}" \
    --arg from "$(git -C "$THETA" rev-parse HEAD 2>/dev/null || echo unknown)$([ -z "$(git -C "$THETA" status --porcelain -- . 2>/dev/null | head -1)" ] || echo ' (uncommitted changes)')" '{
      name: $name, image: $image, cloud: $cloud, disk: $disk,
      entrypoint: ["/bin/bash", "-c"],
      cmd: [("timeout --kill-after=60 " + ((($minutes | tonumber) + 30) * 60 | tostring) + " bash -c " + ($inner | @sh))],
      ports: (if $pub != "" then ["22/tcp"] else [] end),
      env: ({NVIDIA_DRIVER_CAPABILITIES: "all", THETA_COMMIT: $commit, THETA_BENCH_MINUTES: $minutes,
            THETA_IDLE_MINUTES: "10", THETA_BENCH_QUICK: $quick, THETA_BENCH_DEV: $dev,
            THETA_BENCH_SKIP_MAIN: $skip, THETA_MIN_MBPS: $mbps, THETA_LAUNCHED_FROM: $from} + (if $pub != "" then {PUBLIC_KEY: $pub} else {} end)
            + (if $patch != "" then {THETA_PATCH_B64: $patch} else {} end)
            + (if $hfsecret != "" then {HF_TOKEN: ("{{ RUNPOD_SECRET_" + $hfsecret + " }}"), HF_DATASET: $hfds} else {} end)
            + ($ENV | with_entries(select(.key | startswith("THETA_DATAGEN_"))))
            + (if $usdhr != "" then {THETA_DATAGEN_USD_PER_HOUR: $usdhr} else {} end)),
      restarts: {policy: "NEVER", terminateOnExit: true},
      stopAt: $stop
    } + (if $cpu != "" then {cpu: {id: $cpu, vcpuCount: $vcpu}} else {gpu: {id: $gpu, count: 1}} end)'
}

utc_in() { # minutes from now, RFC 3339
  date -u -v+"$1"M +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || date -u -d "+$1 minutes" +%Y-%m-%dT%H:%M:%SZ
}

LAUNCHED=""
# --code: the newest commit of this checkout's main (THETA_CODE_BASE, default origin/main) under HEAD whose theta/
# tree is a commit of the public mirror (GitHub's API, read only, no key), and the patch from it to HEAD (committed
# work only), credential-scanned first (scripts/secret-scan.sh BASE..HEAD). A patch over 256 KB is refused: push the
# branch with scripts/ci-branch.sh and pass --commit instead. THETA_CODE_EXCLUDE="results crates/theta-api/tests/golden" leaves paths out of the patch (the pod
# needs code, not results text; with THETA_CODE_MIRROR_PAIR a cloud session passes the pair it matched by hand).
resolve_code() {
  local base_ref=${THETA_CODE_BASE:-origin/main} mb c tree map
  # THETA_CODE_MIRROR_PAIR=<checkout commit>:<mirror commit>: the pair is known already (its tree matched to a checkout
  # commit by hand); the patch is then from that commit to HEAD, as below.
  if [ -n "${THETA_CODE_MIRROR_PAIR:-}" ]; then
    c=${THETA_CODE_MIRROR_PAIR%%:*}; COMMIT=${THETA_CODE_MIRROR_PAIR##*:}
    git -C "$THETA" rev-parse --verify -q "$c^{commit}" >/dev/null || die "--code: THETA_CODE_MIRROR_PAIR: no commit $c here"
  else
    mb=$(git -C "$THETA" merge-base HEAD "$base_ref") || die "--code: no merge base of HEAD and $base_ref"
    map=$(curl -fsS "https://api.github.com/repos/kkhuong/theta/commits?sha=main&per_page=100" 2>/dev/null | jq -r '.[] | "\(.commit.tree.sha) \(.sha)"') \
      || map=$(mirror_trees) || die "--code: could not read the mirror's commits"
    for c in $(git -C "$THETA" rev-list --first-parent -n 200 "$mb"); do
      tree=$(git -C "$THETA" rev-parse "$c:theta" 2>/dev/null) || continue
      COMMIT=$(echo "$map" | awk -v t="$tree" '$1 == t { print $2; exit }')
      [ -n "$COMMIT" ] && break
    done
    [ -n "$COMMIT" ] || die "--code: none of the last 200 commits of $base_ref under HEAD is on the mirror's main (push with ci-branch.sh, then --commit)"
  fi
  "$THETA/scripts/secret-scan.sh" "$c..HEAD" >&2 || die "--code: the credential scan refused $c..HEAD: nothing was sent"
  local excl=() x
  for x in ${THETA_CODE_EXCLUDE:-}; do excl+=(":(exclude)$x"); done
  PATCH_B64=$(pack_diff --binary "$c" HEAD --relative=theta -- . ':(exclude)results/gpu_cloud' ${excl[@]+"${excl[@]}"})
  if [ ${#PATCH_B64} -gt 90000 ] && [ "$SSH" != 1 ]; then
    # Runpod takes a request of at most 100 KB (HTTP 413, 2026-12-24). A script pod builds without the branch's new
    # results, Markdown and THETA_PATCH_EXCLUDE (paths the job does not build), with one line of context.
    local skip=(':(exclude)results' ':(exclude)*.md' ${excl[@]+"${excl[@]}"})
    for x in ${THETA_PATCH_EXCLUDE:-}; do skip+=(":(exclude)$x"); done
    PATCH_B64=$(pack_diff -U1 --binary "$c" HEAD --relative=theta -- . "${skip[@]}")
    note "code: the patch leaves out results/, Markdown and '${THETA_PATCH_EXCLUDE:-}' (Runpod's request limit)"
    [ ${#PATCH_B64} -le 90000 ] || die "--code: the patch is still ${#PATCH_B64} bytes (over 90 KB): name paths the job does not build in THETA_PATCH_EXCLUDE, or push the branch with ci-branch.sh and pass --commit"
  fi
  if [ ${#PATCH_B64} -gt 262144 ]; then
    # Too big for the pod's environment: an ssh box takes it over ssh once ready (`push_patch`); a script pod cannot.
    [ "$SSH" = 1 ] || die "--code: the patch is ${#PATCH_B64} bytes base64 (over 256 KB): push the branch with ci-branch.sh and pass --commit"
    PATCH_FILE=$(mktemp); echo "$PATCH_B64" | base64 -d > "$PATCH_FILE"; PATCH_B64=""
    note "code: the patch goes over ssh once the box is ready ($(wc -c < "$PATCH_FILE") bytes gzip)"
  fi
  local with="a ${#PATCH_B64}-byte patch to HEAD"
  [ -n "$PATCH_B64$PATCH_FILE" ] || with="no patch: HEAD has nothing more to send"
  note "code: mirror commit ${COMMIT:0:12} (= $(git -C "$THETA" rev-parse --short "$c"):theta) + $with"
}

# `git diff` with these arguments as gzip and base64; nothing at all for an empty diff: the pod's `git apply` refuses an empty patch
# (2026-12-26: HEAD was the mirrored commit itself).
pack_diff() {
  git -C "$THETA" diff "$@" | {
    IFS= read -r first || exit 0
    { printf '%s\n' "$first"; cat; } | gzip -9 | base64 | tr -d '\n'
  }
}

cmd_launch() {
  local r est spent live total name stop body resp bal
  [ "$CODE" = 1 ] && [ -z "$COMMIT" ] && [ -z "$PATCH_B64" ] && resolve_code
  [ -n "$COMMIT" ] || [ "$SSH" = 1 ] || [ -n "$BUNDLE" ] || COMMIT=$(mirror_head)
  [ -n "$COMMIT" ] || [ "$SSH" = 1 ] || [ -n "$BUNDLE" ] || die "no --commit and the mirror's head could not be read"
  [ -z "$BUNDLE" ] || [ -f "$BUNDLE" ] || die "--bundle $BUNDLE: no such file"
  # The pod fetches one commit by name, and GitHub serves only a full id: an abbreviated one failed the fetch, which
  # read as a slow network and marked a good host bad (2026-12-22).
  if [ -n "$COMMIT" ] && ! printf '%s' "$COMMIT" | grep -Eq '^[0-9a-f]{40}$'; then
    COMMIT=$(git -C "$THETA" rev-parse --verify -q "$COMMIT^{commit}") || die "--commit: not a commit here (give the full 40-character id)"
  fi
  # Prices and balance are reads: they run even in a dry run, so the guard below is the real one.
  r=$(DRY=0 rate) || die "$(machine) is not offered (runpod.sh price --all / price --cpu)"
  POD_RATE=$r  # the pod's price per hour: the datagen worker's status file reports spend from it
  est=$(awk -v r="$r" -v m="$MINUTES" 'BEGIN { printf "%.2f", r * (m + 30) / 60 }')
  # The guard counts the account's spending (deposited - balance), not the ledger: ledger rows on unmerged branches
  # are invisible here (it said $1.84 when the account had spent ~$8.95, 2026-12-20). An unreadable balance refuses.
  bal=$(account_balance) || die "refused: the account balance could not be read (the guard needs it)"
  spent=$(account_spent "$bal")
  # Pods still running (launch records) count for the rest of their worst case: a second launch while one runs must
  # not pass the guard (review 2026-12-20).
  live=$(live_remaining)
  spent=$(awk -v a="$spent" -v b="$live" 'BEGIN { printf "%.2f", a + b }')
  total=$(awk -v a="$spent" -v b="$est" 'BEGIN { printf "%.2f", a + b }')
  echo "machine:        $(machine)"
  echo "price:          \$$r/h"
  echo "planned:        $MINUTES min of work; hard stop at $((MINUTES + 30)) min"
  echo "estimated cost: \$$est (worst case, the full $((MINUTES + 30)) min)"
  echo "balance:        \$$bal (deposited \$$DEPOSITED: THETA_GPU_DEPOSITED)"
  echo "spent so far:   \$$spent (account: deposited - balance, plus \$$live still to come from running pods)"
  echo "after this:     \$$total of the \$$BUDGET budget"
  echo "commit:         $COMMIT ($MIRROR)"
  echo "image:          $IMAGE, container disk $DISK GB"
  if [ "$SSH" = 1 ]; then echo "mode:           ssh box (no script; rsync work in)"; else echo "script:         $SCRIPT"; fi
  awk -v t="$total" -v b="$BUDGET" 'BEGIN { exit !(t > b) }' && die "refused: \$$total would pass the \$$BUDGET budget"
  if [ "$YES" != 1 ] && [ "$DRY" != 1 ]; then die "not launched: add --yes to launch (the owner approves the cost first)"; fi
  name="$PREFIX-$(date -u +%Y%m%d-%H%M%S)"
  stop=$(utc_in $((MINUTES + 30)))
  body=$(pod_body "$name" "$stop")
  resp=$(api POST "$V2/pods" "$body") || die "create failed"
  if [ "$DRY" = 1 ]; then LAUNCHED=dry-run-pod; return 0; fi
  LAUNCHED=$(echo "$resp" | jq -r '.id')
  [ -n "$LAUNCHED" ] && [ "$LAUNCHED" != null ] || die "create answered without an id: $resp"
  mkdir -p "$THETA/results/gpu_cloud"
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$LAUNCHED" "$(if [ -n "$CPU" ]; then echo "CPU $CPU x$VCPU"; else echo "$GPU"; fi)" "$CLOUD" "$r" "$MINUTES" "${COMMIT:--}" "$(date -u +%s)" "$([ "$SSH" = 1 ] && echo ssh || echo script)" "$RESULTS" "$PRIVATE" > "$THETA/results/gpu_cloud/.pod-$LAUNCHED"
  echo "launched pod $LAUNCHED ($name); Runpod stops it at $stop"
  start_watchdog "$LAUNCHED" $(((MINUTES + 30) * 60))
  start_sync "$LAUNCHED"
  { [ -z "$CPU" ] && [ "${THETA_GPU_HEALTH:-1}" != 0 ]; } || [ -n "$COMMIT" ] || return 0
  local h=0
  wait_health "$LAUNCHED" || h=$?
  [ "$h" = 0 ] && [ -n "$PATCH_FILE" ] && { push_patch "$LAUNCHED" || h=2; }
  [ "$h" = 0 ] && [ -n "$BUNDLE" ] && { push_bundle "$LAUNCHED" || h=2; }
  [ "$h" = 0 ] && return 0
  [ "$h" = 2 ] && { POD_ARG=$LAUNCHED NOJOB=1 REASON="patch failed" cmd_terminate || true; die "the patch did not apply on the mirror commit: nothing to retry"; }
  # Unhealthy: terminated (its cost in the ledger), the host marked bad, and another try (secure cloud after a
  # community host failed: another pool of machines).
  local bad=$LAUNCHED
  POD_ARG=$bad NOJOB=1 REASON="unhealthy host (GPU or network)" cmd_terminate || note "TERMINATE FAILED for $bad: runpod.sh cleanup NOW"
  [ "$RETRIES" -gt 0 ] || die "the host was unhealthy (GPU or network) and no retries are left (--retries N)"
  RETRIES=$((RETRIES - 1))
  [ "$CLOUD" = community ] && { note "retrying on secure cloud"; CLOUD=secure; } || note "retrying"
  cmd_launch
}

# --bundle: the tarball (gzip) as base64 in pieces of 96 KB, each cut into arguments of 4000 characters of one exec call
# (`POST /v2/pods/{id}/exec`: at most 256 arguments of 4096), appended to /root/bundle.b64, then decoded, checked against its
# sha256 and unpacked into /opt/theta, where the waiting pod command goes on.
push_bundle() { # pod
  local pod=$1 b64 n i chunk body sum
  b64=$(base64 < "$BUNDLE" | tr -d '\n'); sum=$(sha256sum "$BUNDLE" | cut -d' ' -f1); n=${#b64}
  api POST "$V2/pods/$pod/exec" '{"command": ["sh", "-c", "rm -f /root/bundle.b64; touch /root/bundle.b64"], "timeoutSeconds": 20}' > /dev/null || { note "exec failed on $pod"; return 1; }
  # A call's body is an argument of curl (at most ~128 KB on Linux): 96,000 characters of base64 per call, 24 arguments of 4000.
  for ((i = 0; i < n; i += 96000)); do
    chunk=${b64:i:96000}
    body=$(printf '%s' "$chunk" | jq -Rsc '{command: (["sh", "-c", "for a in \"$@\"; do printf %s \"$a\"; done >> /root/bundle.b64", "sh"] + [range(0; length; 4000) as $k | .[$k:$k + 4000]]), timeoutSeconds: 20}')
    api POST "$V2/pods/$pod/exec" "$body" > /dev/null || { note "the bundle's piece at $i did not reach $pod"; return 1; }
  done
  body=$(jq -cn --arg s "$sum" '{command: ["sh", "-c", "base64 -d /root/bundle.b64 > /root/bundle.tgz && [ \"$(sha256sum /root/bundle.tgz | cut -d\" \" -f1)\" = \"$1\" ] && tar xzf /root/bundle.tgz -C /opt/theta && touch /root/bundle.ok && echo THETA-BUNDLE-OK", "sh", $s], timeoutSeconds: 25}')
  api POST "$V2/pods/$pod/exec" "$body" | jq -r '.stdout // ""' | grep -q THETA-BUNDLE-OK || { note "the bundle did not unpack on $pod"; return 1; }
  note "bundle on $pod ($(wc -c < "$BUNDLE") bytes gzip, through exec)"
}

# A patch too big for the environment, into an ssh box's /opt/theta once its sshd answers (2 minutes at most).
push_patch() { # pod
  local i sshc
  for i in $(seq 1 12); do
    sshc=$(cmd_ssh_for "$1")
    [ -n "$sshc" ] && $sshc -o ConnectTimeout=15 true 2>/dev/null && break
    sshc=""; sleep 10
  done
  [ -n "$sshc" ] || { note "no ssh to $1 for the patch"; return 1; }
  $sshc -o ConnectTimeout=15 'cd /opt/theta && gunzip | git apply --whitespace=nowarn && echo THETA-PATCH-OK' < "$PATCH_FILE" 2>/dev/null | grep -q THETA-PATCH-OK \
    || { note "the patch did not apply on $1"; return 1; }
  note "patch applied on $1 ($(wc -c < "$PATCH_FILE") bytes gzip, over ssh)"
}
cmd_ssh_for() { # pod: its direct ssh command, or nothing
  api GET "$V2/pods/$1" 2>/dev/null | jq -r 'if .ssh.direct then "ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -p \(.ssh.direct.port) root@\(.ssh.direct.host)" else empty end' 2>/dev/null || true
}

# The pod's GPU health (`health_command`) from its log, and its host against the bad-host list: 0 healthy, 1 not.
# A host already in the list is refused without waiting. Up to 15 minutes (the image's apt and the probe's build).
BAD_HOSTS="$THETA/results/gpu_cloud/.bad_hosts.tsv"
host_of() { # pod: machine id, else the ssh host, else "-"
  local m
  m=$(gql "$(printf 'query { pod(input:{podId:"%s"}) { machineId } }' "$1")" 2>/dev/null | jq -r '.data.pod.machineId // empty' 2>/dev/null || true)
  [ -n "$m" ] || m=$(api GET "$V2/pods/$1" 2>/dev/null | jq -r '.ssh.direct.host // empty' 2>/dev/null || true)
  echo "${m:--}"
}
wait_health() { # pod
  local pod=$1 host deadline log line
  deadline=$(( $(date +%s) + 900 ))
  note "health check of $pod ($([ -z "$CPU" ] && echo "GPU: nvidia-smi, /dev/nvidia-uvm, cuInit + context + 1 MiB; ")$([ -n "$COMMIT" ] && echo "network: the one-commit fetch at ${THETA_MIN_MBPS:-5}+ MB/s"))"
  while [ "$(date +%s)" -lt "$deadline" ]; do
    host=$(host_of "$pod")
    if [ "$host" != - ] && [ -f "$BAD_HOSTS" ] && cut -f3 "$BAD_HOSTS" | grep -qxF "$host"; then
      note "$pod landed on $host, a host marked bad earlier"
      return 1
    fi
    log=$(logs_raw "$pod" 0 2>/dev/null | grep -E 'THETA-GPU-(OK|UNHEALTHY)|gpu probe:|THETA-NET|THETA-PATCH-FAILED|THETA-POD-READY' || true)
    if echo "$log" | grep -q THETA-PATCH-FAILED; then note "the patch did not apply on $pod"; return 2; fi
    if [ -n "$COMMIT" ] && echo "$log" | grep -q THETA-POD-READY; then note "ready on $host: $(echo "$log" | grep 'THETA-NET OK' | tail -1)"; return 0; fi
    if [ -z "$COMMIT" ] && echo "$log" | grep -q THETA-GPU-OK; then note "GPU healthy on $host"; return 0; fi
    if echo "$log" | grep -q 'THETA-NET SLOW'; then
      line="slow network: $(echo "$log" | grep 'THETA-NET SLOW' | tail -1 | sed 's/.*THETA-NET SLOW //')"
      mkdir -p "$(dirname "$BAD_HOSTS")"
      printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$pod" "$host" "${CPU:-$GPU}" "$CLOUD" "$line" >> "$BAD_HOSTS"
      note "SLOW NETWORK on $host: $line (recorded in $BAD_HOSTS)"
      return 1
    fi
    if echo "$log" | grep -q THETA-GPU-UNHEALTHY; then
      line=$(echo "$log" | grep 'gpu probe:' | tail -1)
      mkdir -p "$(dirname "$BAD_HOSTS")"
      printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$pod" "$host" "$GPU" "$CLOUD" "${line:-unhealthy}" >> "$BAD_HOSTS"
      note "UNHEALTHY GPU on $host: ${line:-nvidia-smi or /dev/nvidia-uvm failed} (recorded in $BAD_HOSTS)"
      return 1
    fi
    case $(api GET "$V2/pods/$pod" 2>/dev/null | jq -r '.status' 2>/dev/null || echo unknown) in
      EXITED|TERMINATED|ERROR) note "$pod stopped before its health check printed"; return 1 ;;
    esac
    sleep 15
  done
  note "no health result from $pod in 15 minutes"
  return 1
}

# The local watchdog: terminates the pod after SECONDS even if this shell dies (needs this Mac awake and online;
# the pod's own `timeout` + terminateOnExit and Runpod's stopAt do not).
start_watchdog() { # pod seconds
  [ "$DRY" = 1 ] && { note "dry run: a watchdog would terminate $1 after $2 s"; return 0; }
  local log="$THETA/results/gpu_cloud/.watchdog-$1.log"
  nohup bash -c 'sleep "$1"; "$2" terminate "$3" --reason watchdog' _ "$2" "$HERE/runpod.sh" "$1" > "$log" 2>&1 &
  disown || true
  note "watchdog pid $! terminates $1 in $(( $2 / 60 )) min (log $log)"
}

cmd_ssh() {
  api GET "$V2/pods/$POD_ARG" | jq -r 'if .ssh.direct then "ssh -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -p \(.ssh.direct.port) root@\(.ssh.direct.host)" else "no direct ssh yet (status \(.status)); try again in a minute" end'
}

# A pod is gone (Runpod answers 404 for it) and what Runpod billed for it (billing lags by up to an hour).
cmd_gone() {
  local out billed
  [ -n "$POD_ARG" ] || die "gone needs a pod id"
  if out=$(api GET "$V2/pods/$POD_ARG" 2>&1); then
    out="STILL THERE: $(echo "$out" | jq -r '.status // "?"' 2>/dev/null)"
  else
    case $out in "HTTP 404"*) out="gone (404)" ;; *) out="unknown: ${out:0:80}" ;; esac
  fi
  billed=$(api GET "$V2/billing/pods?podId=$POD_ARG&bucketSize=day&lastN=2" 2>/dev/null | jq -r '.metadata.totals.totalAmount // empty' 2>/dev/null || true)
  echo "$POD_ARG: $out; billed ${billed:-unknown}"
  case $out in gone*) ;; *) return 1 ;; esac
}

cmd_status() {
  if [ -n "$POD_ARG" ]; then
    api GET "$V2/pods/$POD_ARG" | jq '{id, name, status, cost, dataCenterId, gpu, createdAt, startedAt, stopAt, runtime}' ||
      gql "$(printf 'query { pod(input:{podId:"%s"}) { id name desiredStatus costPerHr runtime { uptimeInSeconds } } }' "$POD_ARG")" | jq '.data.pod'
  else
    api GET "$V2/pods" | jq -r --arg p "$PREFIX-" '[.pods[] | select(.name | startswith($p))] |
      if length == 0 then "no theta-bench pods" else .[] | "\(.id)\t\(.name)\t\(.status)\t$\(.cost)/h\t\(.stopAt)" end'
  fi
}

# The container log as plain lines (SSE `data: {"line": ...}` events), backfilling up to 5000 lines.
logs_raw() { # pod follow
  load_key
  # The key goes to curl as its config on stdin (`-K -`): not in argv, not in the environment, and (unlike a process
  # substitution held across the pipeline, which Linux's bash closed: "-K: error encountered when reading a file", 2026-12-23)
  # also on Linux.
  local args=(-sS -N -K - -H 'Accept: text/event-stream')
  [ "$2" = 1 ] || args+=(-m 60)
  [ "$DRY" = 1 ] && { echo "--- dry run: GET $V2/pods/$1/logs?source=container&tail=5000 (Authorization: Bearer <redacted>)" >&2; return 0; }
  printf 'header = "Authorization: Bearer %s"\n' "$KEY" | curl "${args[@]}" "$V2/pods/$1/logs?source=container&tail=5000" | sed -un 's/^data: //p' | jq -r --unbuffered '.line // empty' || true
}

cmd_logs() { logs_raw "$POD_ARG" "$FOLLOW"; }

# `bundle POD --bundle FILE`: the bundle into a pod that is already waiting for it (a `run` that was interrupted).
cmd_bundle() { [ -n "$BUNDLE" ] && [ -f "$BUNDLE" ] || die "bundle POD --bundle FILE"; push_bundle "$POD_ARG"; }

cmd_fetch() {
  if [ "$DRY" != 1 ] && [ "$(pod_field "$POD_ARG" 8)" = ssh ]; then pull_pod "$POD_ARG" final; return; fi
  local f="$THETA/results/gpu_cloud/.log-$POD_ARG.txt"
  mkdir -p "$(dirname "$f")"
  logs_raw "$POD_ARG" 0 > "$f"
  [ "$DRY" = 1 ] && return 0
  if ! grep -q 'THETA-RESULTS-END' "$f"; then
    note "no complete results block in the log yet; trying exec (cat the tarball)"
    fetch_exec "$POD_ARG" "$f" || die "no results yet (log saved in $f)"
  fi
  fetch_from_text "$f"
}

# Fallback: read the tarball through POST /v2/pods/{id}/exec (stdout capped at 1 MiB).
fetch_exec() { # pod logfile
  local body resp
  body=$(jq -cn '{command: ["sh", "-c", "t=$(cat /workspace/theta-bench/done /root/theta-bench/done 2>/dev/null | head -1); [ -n \"$t\" ] && cat /root/theta-bench/summary.txt /workspace/theta-bench/summary.txt 2>/dev/null; echo \"=====THETA-RESULTS-BEGIN $(basename $t) sha256=$(sha256sum $t | cut -d\" \" -f1)=====\"; base64 -w 1000 $t; echo =====THETA-RESULTS-END====="], timeoutSeconds: 25}')
  resp=$(api POST "$V2/pods/$1/exec" "$body") || return 1
  echo "$resp" | jq -r '.stdout' > "$2"
  grep -q 'THETA-RESULTS-END' "$2"
}

# Decode a results block from any saved log: console copy-paste (timestamps or other prefixes before each line are
# dropped: the base64 is the last field), the API's lines, or bench_gpu.sh's own stdout.
fetch_from_text() { # file
  local f=$1 hdr name sum tmp got dest
  [ -r "$f" ] || die "cannot read $f"
  hdr=$(grep -o '=====THETA-RESULTS-BEGIN [^ ]* sha256=[0-9a-f]*=====' "$f" | tail -1)
  [ -n "$hdr" ] || die "no =====THETA-RESULTS-BEGIN ...===== line in $f"
  name=$(echo "$hdr" | sed 's/=====THETA-RESULTS-BEGIN \([^ ]*\) .*/\1/')
  sum=$(echo "$hdr" | sed 's/.*sha256=\([0-9a-f]*\)=====/\1/')
  tmp=$(mktemp -d)
  # The last block (a restarted pod prints it again): lines after the last BEGIN up to END, last field of each.
  awk -v h="$hdr" 'index($0, h) { buf = ""; on = 1; next } /=====THETA-RESULTS-END=====/ { if (on) { out = buf }; on = 0; next }
       on { n = split($0, a, /[ \t]+/); if (n) buf = buf a[n] } END { printf "%s", out }' "$f" | tr -cd 'A-Za-z0-9+/=' > "$tmp/b64"
  (base64 -d < "$tmp/b64" 2>/dev/null || base64 -D < "$tmp/b64") > "$tmp/$name"
  got=$( (shasum -a 256 "$tmp/$name" 2>/dev/null || sha256sum "$tmp/$name") | cut -d' ' -f1)
  [ "$got" = "$sum" ] || die "checksum mismatch for $name (got $got, want $sum): the log is incomplete or was cut; files in $tmp"
  dest="$THETA/results"
  grep -qvE '^((gpu_(cubecl_|twins_)?|reference_solver_)cloud|gpu_tests)_[^/]*/' < <(tar -tzf "$tmp/$name") && die "unexpected paths in $name (left in $tmp)"
  tar -C "$dest" -xzf "$tmp/$name"
  rm -rf "$tmp"
  echo "results: $dest/$(echo "$name" | sed 's/\.tgz$//')/ (checksum ok)"
  [ ! -f "$dest/${name%.tgz}/summary.txt" ] || cat "$dest/${name%.tgz}/summary.txt"
}

# --- Results kept on this Mac -----------------------------------------------------------------------------------------
pod_field() { cut -f"$2" "$THETA/results/gpu_cloud/.pod-$1" 2>/dev/null || true; } # pod column of its launch record
pod_dest() { # pod: where its files are kept; --private pods (library data) under a git-ignored folder
  if [ "$(pod_field "$1" 10)" = 1 ]; then echo "$THETA/results/gpu_cloud/.private/$1"; else echo "$THETA/results/gpu_cloud/pods/$1"; fi
}
limit() { # seconds command...: stops waiting for the command after that long
  local s=$1 p k rc=0; shift
  "$@" & p=$!
  (sleep "$s"; kill "$p") >/dev/null 2>&1 & k=$!
  wait "$p" || rc=$?
  kill "$k" 2>/dev/null || true
  return "$rc"
}

# Moves every file under NEW into KEPT. A file that changed other than by growing at its end (a log) keeps its older
# copy as NAME.N.old: a job that overwrites or restarts its output loses nothing. Files deleted in the pod stay here.
keep_files() { # new kept
  local f old n
  (cd "$1" && find . -type f -print) | while IFS= read -r f; do
    old="$2/$f"
    mkdir -p "$(dirname "$old")"
    if [ -f "$old" ] && ! head -c "$(wc -c < "$old" | tr -d ' ')" "$1/$f" | cmp -s - "$old"; then
      n=1; while [ -e "$old.$n.old" ]; do n=$((n + 1)); done
      mv "$old" "$old.$n.old" || return 1
    fi
    mv "$1/$f" "$old" || return 1
  done
}

# Copies an ssh box's results folder here. `final`: every file compared with the pod's sha256 list (taken before the
# copy), the folder must hold more than the machine record, and the list is saved as SHA256SUMS; up to 3 tries (a file still being written
# does not match).
pull_pod() { # pod [final]
  local pod=$1 final=${2:-} dir dest tmp sshc try
  dir=$(pod_field "$pod" 9); dir=${dir:-$RESULTS}
  dest=$(pod_dest "$pod"); mkdir -p "$dest"
  sshc=$(cmd_ssh_for "$pod")
  [ -n "$sshc" ] || { note "no ssh to $pod: its results were not copied"; return 1; }
  sshc="$sshc -o ConnectTimeout=15 -o ServerAliveInterval=10 -o ServerAliveCountMax=3 -o BatchMode=yes -o LogLevel=ERROR"
  $sshc "bash -s -- $dir" < "$HERE/machine_info.sh" >/dev/null 2>&1 || note "$pod: the machine record (pod_machine.txt) could not be written"
  for try in 1 2 3; do
    tmp=$(mktemp -d "$(dirname "$dest")/.pull-XXXXXX")
    if $sshc "cd $dir && find . -type f -exec sha256sum {} +" < /dev/null > "$tmp/sums" 2>/dev/null \
      && mkdir "$tmp/new" && $sshc "cd $dir && find . -type f -print0 | tar --null -czf - -T -" < /dev/null 2>/dev/null | tar -C "$tmp/new" -xzf - 2>/dev/null \
      && { [ "$final" != final ] || { grep -qv ' ./pod_machine.txt$' "$tmp/sums" && (cd "$tmp/new" && shasum -a 256 -c "$tmp/sums" >/dev/null 2>&1); }; } \
      && keep_files "$tmp/new" "$dest"; then
      if [ "$final" = final ]; then
        mv "$tmp/sums" "$dest/SHA256SUMS"
        { echo "pod: $pod"; echo "machine: $(pod_field "$pod" 2) ($(pod_field "$pod" 3))"; echo "commit: $(pod_field "$pod" 6)"; echo "folder: $dir"; echo "fetched: $(date -u +%Y-%m-%dT%H:%M:%SZ)"; } > "$dest/POD.txt"
        note "results of $pod: $(wc -l < "$dest/SHA256SUMS" | tr -d ' ') files in $dest (checksums ok): commit them"
      fi
      rm -rf "$tmp"; return 0
    fi
    [ -s "$tmp/sums" ] || [ "$final" != final ] || note "try $try: nothing readable in $dir of $pod"
    rm -rf "$tmp"
    [ "$final" = final ] || return 1
    [ "$try" = 3 ] || sleep "${THETA_PULL_RETRY:-5}"
  done
  note "the results of $pod could not be copied and verified"
  return 1
}

save_pod_log() { # pod: a script pod's log so far
  local dest tmp
  dest=$(pod_dest "$1"); mkdir -p "$dest"
  tmp=$(mktemp -d "$(dirname "$dest")/.pull-XXXXXX")
  logs_raw "$1" 0 > "$tmp/pod.log" 2>/dev/null || true
  if [ -s "$tmp/pod.log" ]; then keep_files "$tmp" "$dest"; fi
  rm -rf "$tmp"
}

start_sync() { # pod
  [ "$DRY" = 1 ] && return 0
  local base="$THETA/results/gpu_cloud"
  nohup "$HERE/runpod.sh" sync-loop "$1" > "$base/.sync-$1.log" 2>&1 < /dev/null &
  echo $! > "$base/.sync-$1.pid"
  note "results of $1 are copied here every $SYNC s"
}
stop_sync() { # pod: only the process start_sync made
  local f="$THETA/results/gpu_cloud/.sync-$1.pid" p
  p=$(cat "$f" 2>/dev/null || true)
  if [ -n "$p" ] && ps -p "$p" -o command= 2>/dev/null | grep -q "sync-loop $1"; then kill "$p" 2>/dev/null || true; fi
  rm -f "$f"
}
cmd_sync_loop() { # until the launch record is gone (terminate removes it)
  local meta="$THETA/results/gpu_cloud/.pod-$POD_ARG"
  while sleep "$SYNC"; [ -f "$meta" ]; do
    if [ "$(pod_field "$POD_ARG" 8)" = ssh ]; then pull_pod "$POD_ARG" || true; else save_pod_log "$POD_ARG" || true; fi
  done
}

# Before terminate: the results are here and verified, or terminate refuses. Exceptions: no job ran (NOJOB: an
# unhealthy host, a failed patch, a pod that never started), --discard-results, a pod already gone, and the watchdog,
# which tries for 3 minutes and then terminates whatever came of it (the cost cap wins).
keep_results() { # pod
  local pod=$1 how gone
  if [ "$NOJOB" = 1 ]; then stop_sync "$pod"; return 0; fi
  if [ "$DISCARD" = 1 ]; then stop_sync "$pod"; note "--discard-results: anything on $pod not copied yet is lost"; return 0; fi
  gone=$(api GET "$V2/pods/$pod" 2>&1 >/dev/null || true)
  case $gone in "HTTP 404"*) stop_sync "$pod"; note "$pod is already gone; what was copied is in $(pod_dest "$pod")"; return 0 ;; esac
  how=$(pod_field "$pod" 8)
  if [ -z "$how" ]; then if [ -n "$(cmd_ssh_for "$pod")" ]; then how=ssh; else how=script; fi; fi
  stop_sync "$pod"
  if [ "${REASON:-}" = watchdog ]; then
    if [ "$how" = ssh ]; then limit 180 pull_pod "$pod" final || note "WATCHDOG: the last copy of $pod failed; terminating anyway"
    else limit 180 save_pod_log "$pod" || true; fi
    return 0
  fi
  [ "$FETCHED" = "$pod" ] && return 0
  if [ "$how" = ssh ]; then pull_pod "$pod" final && return 0
  else save_pod_log "$pod" || true; (POD_ARG=$pod; cmd_fetch) && return 0; fi
  [ -f "$THETA/results/gpu_cloud/.pod-$pod" ] && start_sync "$pod"
  note "NOT terminated: the final copy of $pod's results failed. It keeps costing money until the watchdog. Fix the copy (runpod.sh fetch $pod), or pass --discard-results if there is nothing to keep (results folder: --results, default /root/out)"
  return 1
}

# Terminate (never only stop): v2 DELETE, the v1 DELETE as a fallback; then the cost into the ledger.
cmd_terminate() { # uses POD_ARG
  local pod=$POD_ARG meta pod_json rate started mins cost src gpu cloud commit launched_at
  [ "$DRY" = 1 ] || keep_results "$pod" || return 1
  pod_json=$(api GET "$V2/pods/$pod" 2>/dev/null || true)
  if [ "$DRY" = 1 ]; then api DELETE "$V2/pods/$pod"; echo "dry run: would terminate $pod (v1 DELETE $V1/pods/$pod as the fallback)"; return 0; fi
  local v2 v1=""
  if v2=$(api DELETE "$V2/pods/$pod" 2>&1 > /dev/null); then
    echo "terminated $pod (v2)"
  elif v1=$(api DELETE "$V1/pods/$pod" 2>&1 > /dev/null); then
    echo "terminated $pod (v1)"
  elif [ "${v2#HTTP 404}" != "$v2" ] && [ "${v1#HTTP 404}" != "$v1" ]; then
    # Both say that there is no such pod: it ended by itself, or somebody terminated it.
    echo "$pod is already gone (404)"
  else
    printf '%s\n' "$v2" "$v1" >&2
    die "could not terminate $pod: check https://console.runpod.io/pods NOW"
  fi
  [ "$DRY" = 1 ] && return 0
  meta="$THETA/results/gpu_cloud/.pod-$pod"
  [ -f "$meta" ] || { note "no launch record for $pod; add its cost with ledger-add"; return 0; }
  IFS=$'\t' read -r _ gpu cloud rate _ commit launched_at _ < "$meta"
  # Billed time: from the pod's start (else the launch) until now, rounded up to a minute.
  started=$(echo "$pod_json" | jq -r '.startedAt // .createdAt // empty' 2>/dev/null || true)
  local t0=$launched_at
  if [ -n "$started" ]; then
    t0=$(date -u -j -f %Y-%m-%dT%H:%M:%S "${started%%.*}" +%s 2>/dev/null || date -u -d "$started" +%s 2>/dev/null || echo "$launched_at")
    [ "$t0" -gt "$launched_at" ] 2>/dev/null || t0=$launched_at
  fi
  mins=$(( ($(date -u +%s) - t0 + 59) / 60 ))
  cost=$(awk -v r="$rate" -v m="$mins" 'BEGIN { printf "%.3f", r * m / 60 }'); src="estimate (rate x minutes)"
  # Runpod's own figure when billing has it (it lags by up to an hour; `balance` shows the account's).
  local billed
  billed=$(api GET "$V2/billing/pods?podId=$pod&bucketSize=day&lastN=2" 2>/dev/null | jq -r '.metadata.totals.totalAmount // empty' 2>/dev/null || true)
  if [ -n "$billed" ] && awk -v b="$billed" 'BEGIN { exit !(b > 0) }'; then cost=$billed; src="runpod billing"; fi
  ledger_add "$pod" "$gpu" "$cloud" "$rate" "$mins" "$cost" "$src" "$commit" "${REASON:-}"
  rm -f "$meta"
  echo "cost of $pod: \$$cost ($src, $mins min at \$$rate/h)"
}

cmd_cleanup() {
  local ids id
  ids=$(DRY=0 api GET "$V2/pods" | jq -r --arg p "$PREFIX-" '.pods[] | select(.name | startswith($p)) | .id')
  [ -n "$ids" ] || { echo "no theta-bench pods"; return 0; }
  for id in $ids; do POD_ARG=$id; cmd_terminate || note "terminate $id failed"; done
}

cmd_run() {
  [ "$YES" = 1 ] || [ "$DRY" = 1 ] || die "run launches a pod: add --yes (the owner approves the cost first)"
  cmd_launch
  [ "$DRY" = 1 ] && { note "dry run: would follow the log until the results block, fetch, then terminate"; return 0; }
  local pod=$LAUNCHED log="$THETA/results/gpu_cloud/.log-$LAUNCHED.txt" deadline status
  # Whatever happens from here (error, Ctrl-C, results), the pod is terminated, once its results are on this Mac (or
  # it never ran a job). Without them it is left to the watchdog, so they can still be fetched by hand.
  NOJOB=1
  trap 'POD_ARG='"$pod"'; REASON=run; cmd_terminate || note "NOT terminated (see above): fix it and runpod.sh terminate '"$pod"'; the watchdog ends it anyway"' EXIT
  trap 'exit 130' INT TERM
  deadline=$(( $(date +%s) + (MINUTES + 25) * 60 ))
  note "waiting for $pod to run"
  while :; do
    status=$(api GET "$V2/pods/$pod" | jq -r '.status' || echo unknown)
    case $status in RUNNING) break ;; EXITED|ERROR|TERMINATED) die "pod $pod is $status before running" ;; esac
    [ "$(date +%s)" -lt "$deadline" ] || die "pod never started"
    sleep 15
  done
  NOJOB=0
  note "running; following the log into $log"
  : > "$log"
  while [ "$(date +%s)" -lt "$deadline" ]; do
    # The stream drops now and then: reconnect with the full backfill, keep the longest copy.
    logs_raw "$pod" 1 > "$log.part" &
    local cpid=$!
    while kill -0 "$cpid" 2>/dev/null; do
      grep -q 'THETA-RESULTS-END' "$log.part" 2>/dev/null && break
      [ "$(date +%s)" -lt "$deadline" ] || break
      sleep 10
    done
    kill "$cpid" 2>/dev/null || true; wait "$cpid" 2>/dev/null || true
    [ "$(wc -c < "$log.part")" -ge "$(wc -c < "$log")" ] && mv "$log.part" "$log"
    grep -q 'THETA-RESULTS-END' "$log" && break
    status=$(api GET "$V2/pods/$pod" | jq -r '.status' 2>/dev/null || echo gone)
    case $status in RUNNING) sleep 5 ;; *) note "pod is $status"; break ;; esac
  done
  if grep -q 'THETA-RESULTS-END' "$log"; then
    (fetch_from_text "$log") && FETCHED=$pod || note "decode failed; the log is in $log"
  else
    fetch_exec "$pod" "$log.exec" && (fetch_from_text "$log.exec") && FETCHED=$pod || note "no results (log in $log)"
  fi
}

cmd_ledger_add() {
  [ -n "$COST" ] || die "ledger-add needs --cost USD"
  local r
  r=$(awk -v c="$COST" -v m="$MINUTES" 'BEGIN { if (m > 0) printf "%.3f", c * 60 / m; else print "" }')
  ledger_add "${POD_ARG:-console}" "$GPU" "$CLOUD" "$r" "$MINUTES" "$COST" "manual" "${COMMIT:-}" "$NOTE"
}

# ---------------------------------------------------------------------------------------------------------------
[ $# -ge 1 ] || { sed -n '2,26p' "$0" | sed 's/^# \{0,1\}//'; exit 1; }
CMD=$1; shift
REASON=""
while [ $# -gt 0 ]; do
  case $1 in
    --gpu) GPU=$2; shift ;;
    --cloud) CLOUD=$2; shift ;;
    --minutes) MINUTES=$2; shift ;;
    --commit) COMMIT=$2; shift ;;
    --script) SCRIPT=$2; shift ;;
    --hf-secret) HF_SECRET=$2; shift ;;
    --cpu) CPU=$2; CLOUD=secure; shift ;;
    --vcpu) VCPU=$2; shift ;;
    --ssh) SSH=1 ;;
    --cost) COST=$2; shift ;;
    --pod) POD_ARG=$2; shift ;;
    --note) NOTE=$2; shift ;;
    --reason) REASON=$2; shift ;;
    --retries) RETRIES=$2; shift ;;
    --code) CODE=1 ;;
    --bundle) BUNDLE=$2; shift ;;
    --results) RESULTS=$2; shift ;;
    --private) PRIVATE=1 ;;
    --discard-results) DISCARD=1 ;;
    --yes) YES=1 ;;
    --dry-run) DRY=1 ;;
    --quick) QUICK=1 ;;
    --follow) FOLLOW=1 ;;
    --all) ALL=1 ;;
    -h|--help) sed -n '2,26p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) die "unknown option $1" ;;
    *) if [ "$CMD" = fetch-from-text ]; then FILE=$1; else POD_ARG=$1; fi ;;
  esac
  shift
done
case $CLOUD in secure|community) ;; *) die "--cloud secure or community" ;; esac
case $SCRIPT in scripts/gpu-cloud/*.sh) ;; *) die "--script scripts/gpu-cloud/NAME.sh" ;; esac
case $SCRIPT in *[!A-Za-z0-9_./-]*|*..*) die "--script: a plain path under scripts/gpu-cloud/" ;; esac
[ -f "$THETA/$SCRIPT" ] || die "--script $SCRIPT: no such file in this checkout"
case $SCRIPT in */datagen_pod.sh) HF_SECRET=${HF_SECRET:-HF_TOKEN} ;; esac
case $HF_SECRET in *[!A-Za-z0-9_-]*) die "--hf-secret: a Runpod Secret name (letters, digits, _ and -)" ;; esac
case $HF_DATASET_POD in */*) ;; *) die "THETA_HF_DATASET: owner/name" ;; esac
case $RESULTS in /*) ;; *) die "--results: an absolute directory in the pod" ;; esac
case $RESULTS in *[!A-Za-z0-9_./-]*|*..*) die "--results: a plain absolute path" ;; esac
case $VCPU in ''|*[!0-9]*) die "--vcpu N (a power of two)" ;; esac
case $MINUTES in ''|*[!0-9]*) die "--minutes N (whole minutes)" ;; esac
case $RETRIES in ''|*[!0-9]*) die "--retries N (unhealthy GPU hosts tried again, default 2)" ;; esac
[ "$MINUTES" -ge 10 ] && [ "$MINUTES" -le 180 ] || die "--minutes between 10 and 180"
case $GPU in "AMD "*) note "AMD: Vulkan through Mesa RADV in the container, untested on Runpod; secure cloud only" ;; esac

case $CMD in
  price) cmd_price ;;
  balance) cmd_balance ;;
  launch) cmd_launch ;;
  status) cmd_status ;;
  gone) cmd_gone ;;
  sync-loop) [ -n "$POD_ARG" ] || die "sync-loop POD"; cmd_sync_loop ;;
  logs) [ -n "$POD_ARG" ] || die "logs POD"; cmd_logs ;;
  bundle) [ -n "$POD_ARG" ] || die "bundle POD --bundle FILE"; cmd_bundle ;;
  fetch) [ -n "$POD_ARG" ] || die "fetch POD"; cmd_fetch ;;
  terminate) [ -n "$POD_ARG" ] || die "terminate POD"; cmd_terminate ;;
  cleanup) cmd_cleanup ;;
  run) cmd_run ;;
  fetch-from-text) [ -n "$FILE" ] || die "fetch-from-text FILE"; fetch_from_text "$FILE" ;;
  ledger-add) cmd_ledger_add ;;
  start-command) start_command; echo ;;
  ssh) [ -n "$POD_ARG" ] || die "ssh POD"; cmd_ssh ;;
  *) die "unknown command $CMD (price, balance, launch, status, logs, fetch, terminate, cleanup, run, fetch-from-text, ledger-add, start-command)" ;;
esac
