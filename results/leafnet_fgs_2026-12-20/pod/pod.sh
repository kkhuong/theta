#!/bin/bash
# Runpod CPU pods for the FGS leaf-net work (on the Mac). scripts/gpu-cloud/runpod.sh does GPU pods from the public
# mirror; this launches CPU pods that run job.sh with the branch's patch. Kevin's standing rules: <= 150 min per pod,
# $15 in all (results/gpu_cloud/ledger.tsv, shared with runpod.sh: its guard counts these pods too), the key in
# ~/.runpod/key never printed, in argv, a URL, the ledger or the pod.
#
#   pod.sh launch NAME MINUTES FLAVOR VCPU RUN EXAMPLES   # prints the pod id; a watchdog terminates it at MINUTES + 15
#   pod.sh logs ID > file      pod.sh fetch ID DIR        pod.sh terminate ID [NOTE]
# PATCH_BASE: the commit the patch is taken against (default 49514ff, main when the branch started; the mirror's main
# must have the same theta/ tree for the files it touches); PATCH_TO: a commit of the branch (default the working tree).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../../.." && pwd)
LEDGER=$THETA/results/gpu_cloud/ledger.tsv
KEYF=$HOME/.runpod/key
auth() { printf 'header = "Authorization: Bearer %s"\n' "$(tr -d ' \n\r' < "$KEYF")"; }
api() { # METHOD URL [BODY]
  if [ -n "${3:-}" ]; then curl -sS -m 60 -X "$1" -K <(auth) -H 'Content-Type: application/json' --data-binary "$3" "$2"
  else curl -sS -m 60 -X "$1" -K <(auth) "$2"; fi
}
price() { # flavor vcpu
  api POST https://api.runpod.io/graphql "$(jq -cn --arg q "query { cpuFlavors(input: {id: \"$1\"}) { specifics(input: {instanceId: \"$1-$2-$(( $2 * 2 ))\"}) { securePrice } } }" '{query: $q}')" \
    | jq -r '.data.cpuFlavors[0].specifics.securePrice'
}
spent() { awk -F'\t' 'NR > 1 && $7 != "" { s += $7 } END { printf "%.2f", s + 0 }' "$LEDGER"; }
live() { cat "$THETA"/results/gpu_cloud/.pod-* 2>/dev/null | awk -F'\t' 'NF >= 5 { s += $4 * ($5 + 30) / 60 } END { printf "%.2f", s + 0 }'; }
case "$1" in
launch)
  name=$2 minutes=$3 flavor=$4 vcpu=$5 run=$6 examples=$7
  [ "$minutes" -le 135 ] || { echo "minutes <= 135 (150 with the watchdog margin)"; exit 1; }
  rate=$(price "$flavor" "$vcpu"); [ -n "$rate" ] && [ "$rate" != null ] || { echo "no price for $flavor-$vcpu"; exit 1; }
  worst=$(awk -v r="$rate" -v m="$minutes" 'BEGIN { printf "%.2f", r * (m + 15) / 60 }')
  total=$(awk -v a="$(spent)" -v b="$(live)" -v c="$worst" 'BEGIN { printf "%.2f", a + b + c }')
  echo "pod $name: $flavor $vcpu vCPU at \$$rate/h, $minutes min (worst case \$$worst); spent \$$(spent) + live \$$(live) -> \$$total of \$15" >&2
  awk -v t="$total" 'BEGIN { exit !(t > 15) }' && { echo "refused: over the \$15 budget"; exit 1; }
  commit=$(git ls-remote https://github.com/kkhuong/theta refs/heads/main | cut -f1)
  patch=$(git -C "$THETA" diff "${PATCH_BASE:-49514ff}" ${PATCH_TO:-} --relative=theta -- . | gzip -9 | base64 | tr -d '\n')
  job=$(base64 < "$HERE/job.sh" | tr -d '\n')
  stop=$(date -u -v+$((minutes + 15))M +%Y-%m-%dT%H:%M:%SZ)
  body=$(jq -cn --arg name "$name" --arg flavor "$flavor" --argjson vcpu "$vcpu" --arg commit "$commit" --arg patch "$patch" \
    --arg job "$job" --arg run "$run" --arg ex "$examples" --arg min "$minutes" --arg stop "$stop" '{
      name: $name, image: "ubuntu:24.04", cloud: "SECURE", disk: 30, cpu: {id: $flavor, vcpuCount: $vcpu}, ports: [],
      env: {THETA_COMMIT: $commit, THETA_PATCH_B64: $patch, THETA_JOB_B64: $job, THETA_RUN: $run, THETA_EXAMPLE: $ex,
            THETA_RUN_MINUTES: (($min | tonumber) - 25 | tostring)},
      entrypoint: ["/bin/bash", "-c"],
      cmd: [("echo $THETA_JOB_B64 | base64 -d > /job.sh; timeout " + ((($min | tonumber) * 60) | tostring) + " bash /job.sh")],
      restarts: {policy: "NEVER", terminateOnExit: true},
      stopAt: $stop
    }')
  resp=$(api POST https://api.runpod.io/v2/pods "$body")
  id=$(echo "$resp" | jq -r '.id // empty' 2>/dev/null)
  [ -n "$id" ] || { echo "create failed: $(echo "$resp" | head -c 600)"; exit 1; }
  mkdir -p "$THETA/results/gpu_cloud"
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$id" "cpu $flavor-$vcpu" secure "$rate" "$minutes" "$commit" "$(date -u +%s)" > "$THETA/results/gpu_cloud/.pod-$id"
  nohup bash -c 'sleep "$1"; "$2" terminate "$3" watchdog' _ $(( (minutes + 15) * 60 )) "$HERE/pod.sh" "$id" > "$THETA/results/gpu_cloud/.watchdog-$id.log" 2>&1 &
  disown || true
  echo "$id"
  ;;
logs)
  curl -sS -N -m 60 -K <(auth) -H 'Accept: text/event-stream' "https://api.runpod.io/v2/pods/$2/logs?source=container&tail=5000" \
    | sed -un 's/^data: //p' | jq -r '.line // empty' 2>/dev/null
  ;;
fetch) # ID DIR: decode the results block of the pod's log into DIR
  f=$(mktemp)
  "$0" logs "$2" > "$f"
  if ! grep -q THETA-RESULTS-END "$f"; then echo "no results yet ($(wc -l < "$f") log lines)"; tail -5 "$f"; exit 1; fi
  mkdir -p "$3"
  sed -n '/=====THETA-RESULTS-BEGIN/,/=====THETA-RESULTS-END/p' "$f" | sed '1d;$d' | tr -d '\n' | base64 -d | tar xzf - -C "$3"
  cp "$f" "$3/pod_log.txt"
  echo "fetched into $3"
  ;;
terminate) # ID [NOTE]
  [ -f "$THETA/results/gpu_cloud/.pod-$2" ] || { echo "$2 already terminated"; exit 0; }
  api DELETE "https://api.runpod.io/v2/pods/$2" >/dev/null
  IFS=$'\t' read -r id gpu cloud rate min commit start < "$THETA/results/gpu_cloud/.pod-$2"
  used=$(( ($(date -u +%s) - start + 59) / 60 ))
  cost=$(awk -v r="$rate" -v m="$used" 'BEGIN { printf "%.3f", r * m / 60 }')
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$2" "$gpu" "$cloud" "$rate" "$used" "$cost" "estimate (rate x minutes)" "$commit+leafnet-fgs patch" "${3:-leafnet_fgs}" >> "$LEDGER"
  unlink "$THETA/results/gpu_cloud/.pod-$2"
  echo "terminated $2: $used min, \$$cost"
  ;;
esac
