#!/bin/bash
# Runpod CPU pods for the leaf-net work (on the Mac). scripts/gpu-cloud/runpod.sh does GPU pods from the public
# mirror; this launches CPU pods that run job.sh with the branch's patch. Standing rules: <= 150 min per pod,
# $15 in all (results/gpu_cloud/ledger.tsv, shared with runpod.sh: its guard counts these pods too), the key in
# ~/.runpod/key never printed, in argv, a URL, the ledger or the pod.
#
#   pod.sh launch NAME MINUTES FLAVOR VCPU RUN EXAMPLES   # prints the pod id; a watchdog terminates it at MINUTES + 15
#   pod.sh logs ID > file      pod.sh fetch ID DIR        pod.sh put ID LOCAL REMOTE      pod.sh terminate ID [NOTE]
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
  if [ -n "${PATCH_PATHS:-}" ]; then  # e.g. "crates :(exclude)crates/*/tests/*" (word-split on purpose)
    patch=$(git -C "$THETA" diff "${PATCH_BASE:-49514ff}" ${PATCH_TO:-} --relative=theta -- $PATCH_PATHS | gzip -9 | base64 | tr -d '\n')
  else
    patch=$(git -C "$THETA" diff "${PATCH_BASE:-49514ff}" ${PATCH_TO:-} --relative=theta -- . ':(exclude)results/leafnet_fgs_2026-12-20/pod*/*' ':(exclude)results/gpu_cloud/*' | gzip -9 | base64 | tr -d '\n')
  fi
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
fetch) # ID DIR: the results tarball read through exec in pieces, its checksum verified, unpacked into DIR
  ex() { api POST "https://api.runpod.io/v2/pods/$2/exec" "$(jq -cn --arg c "$1" '{command: ["bash", "-c", $c]}')"; }
  set -- "$2" "$3"
  info=$(ex 'f=$(ls /tmp/leafnet_fgs_pod_*.tgz 2>/dev/null | head -1); [ -n "$f" ] && echo "$f $(stat -c %s $f) $(sha256sum $f | cut -d" " -f1)"' "$1" | jq -r '.stdout // empty')
  read -r tgz size sum <<< "$info"
  [ -n "${sum:-}" ] || { echo "no results tarball yet"; exit 1; }
  tmp=$(mktemp) part=$(mktemp)
  off=0
  while [ "$off" -lt "$size" ]; do  # an exec now and then returns nothing: each piece's size is checked, 6 tries
    want=$((size - off)); [ "$want" -gt 48000 ] && want=48000
    for try in 1 2 3 4 5 6; do
      ex "tail -c +$((off + 1)) $tgz | head -c 48000 | base64 -w0" "$1" | jq -r '.stdout // empty' 2>/dev/null | base64 -d > "$part" 2>/dev/null
      [ "$(stat -f %z "$part")" = "$want" ] && break
      [ "$try" = 6 ] && { echo "piece at $off failed"; exit 1; }
      sleep 2
    done
    cat "$part" >> "$tmp"
    off=$((off + 48000))
  done
  got=$(shasum -a 256 "$tmp" | cut -d' ' -f1)
  [ "$got" = "$sum" ] || { echo "checksum mismatch ($got vs $sum)"; exit 1; }
  mkdir -p "$2" && tar xzf "$tmp" -C "$2" || { echo "unpack failed"; exit 1; }
  echo "fetched $tgz ($size bytes) into $2"
  ;;
get) # ID REMOTE LOCAL: one file out of the pod through exec (gzip + base64 in pieces)
  ex() { api POST "https://api.runpod.io/v2/pods/$2/exec" "$(jq -cn --arg c "$1" '{command: ["bash", "-c", $c]}')"; }
  ex "gzip -9c $3 > /tmp/get.gz" "$2" >/dev/null
  size=$(ex "stat -c %s /tmp/get.gz" "$2" | jq -r '.stdout' | tr -d '\n')
  [ -n "$size" ] || { echo "no file $3"; exit 1; }
  : > "$4.gz"
  off=0
  while [ "$off" -lt "$size" ]; do
    ex "tail -c +$((off + 1)) /tmp/get.gz | head -c 48000 | base64 -w0" "$2" | jq -r '.stdout' | base64 -d >> "$4.gz"
    off=$((off + 48000))
  done
  gunzip -f "$4.gz" && echo "got $4"
  ;;
put) # ID LOCAL REMOTE: a file into the pod through exec (gzip + base64 in pieces)
  ex() { api POST "https://api.runpod.io/v2/pods/$2/exec" "$(jq -cn --arg c "$1" '{command: ["bash", "-c", $c]}')"; }
  b64=$(gzip -9 < "$3" | base64 | tr -d '\n')
  ex "mkdir -p \$(dirname $4); : > $4.b64" "$2" >/dev/null
  i=0
  while [ $i -lt ${#b64} ]; do
    ex "printf %s '${b64:$i:${PUT_CHUNK:-2000}}' >> $4.b64" "$2" >/dev/null || { echo "put failed at $i"; exit 1; }
    i=$((i + ${PUT_CHUNK:-2000}))
  done
  ex "base64 -d $4.b64 | gunzip > $4 && wc -c < $4" "$2" | jq -r '.stdout'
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
