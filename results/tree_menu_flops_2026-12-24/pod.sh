#!/bin/bash
# Drives a Runpod CPU pod through the v2 exec API (for a machine without outgoing ssh). Launch and terminate with
# scripts/gpu-cloud/runpod.sh. The key is read from ~/.runpod/key and handed to curl on a file descriptor.
#   pod.sh run POD 'shell command'        (at most 25 s: start long jobs with setsid nohup ... &)
#   pod.sh put POD LOCAL REMOTE           (checked by sha256)
#   pod.sh get POD REMOTE_DIR LOCAL_DIR   (a tar of the folder, every file checked by sha256)
set -euo pipefail
V2=https://api.runpod.io/v2
exec_api() { # pod body-file
  curl -sS --fail-with-body --max-time 60 -K <(printf 'header = "Authorization: Bearer %s"\n' "$(tr -d ' \n\r' < ~/.runpod/key)") \
    -H 'Content-Type: application/json' --data-binary @"$2" "$V2/pods/$1/exec"
}
run() { # pod command: stdout, then stderr on stderr
  local t; t=$(mktemp); jq -cn --arg c "$2" '{command: ["bash", "-c", $c], timeoutSeconds: 25}' > "$t"
  exec_api "$1" "$t" > "$t.out" || { cat "$t.out" >&2; rm -f "$t" "$t.out"; return 1; }
  jq -r '.stderr // empty' "$t.out" >&2; jq -j '.stdout // empty' "$t.out"; rm -f "$t" "$t.out"
}
case $1 in
run) run "$2" "$3" ;;
put)
  # The API takes 256 arguments of 4096 characters: the file goes over as base64 arguments, 240 per call.
  b=$(mktemp -d); gzip -9c "$3" | base64 -w 4000 > "$b/all"; split -l 240 "$b/all" "$b/p."; run "$2" ": > '$4.b64'"
  for p in "$b"/p.*; do
    jq -Rn --arg f "$4.b64" '{command: (["bash", "-c", "f=$1; shift; printf %s \"$@\" >> \"$f\"", "_", $f] + [inputs]), timeoutSeconds: 25}' < "$p" > "$b/body"
    exec_api "$2" "$b/body" > /dev/null
  done
  run "$2" "base64 -d '$4.b64' | gunzip > '$4' && rm '$4.b64' && sha256sum '$4' | cut -d' ' -f1" | grep -qx "$(sha256sum "$3" | cut -d' ' -f1)" \
    && echo "put $4: sha256 same"; rm -rf "$b" ;;
get)
  mkdir -p "$4"; run "$2" "tar -C '$3' -czf - . | base64 -w 0" | base64 -d | tar -xzf - -C "$4"
  run "$2" "cd '$3' && find . -type f -exec sha256sum {} +" > "$4/SHA256SUMS.pod"
  (cd "$4" && grep -v SHA256SUMS SHA256SUMS.pod | sha256sum --quiet -c - && echo "get: $(grep -vc SHA256SUMS SHA256SUMS.pod) files, sha256 same") ;;
esac
