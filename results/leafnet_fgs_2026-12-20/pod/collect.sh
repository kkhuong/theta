#!/bin/bash
# Waits for a pod's run to end (job.sh writes "run exit" into /opt/out/machine.txt), fetches its results into DIR and
# terminates it (pod.sh terminate: the ledger gets the minutes used).   collect.sh ID DIR NOTE
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
auth() { printf 'header = "Authorization: Bearer %s"\n' "$(tr -d ' \n\r' < "$HOME/.runpod/key")"; }
for _ in $(seq 1 400); do
  out=$(curl -sS -m 60 -X POST -K <(auth) -H 'Content-Type: application/json' \
    --data-binary '{"command":["bash","-c","grep -h run.exit /opt/out/machine.txt"]}' \
    "https://api.runpod.io/v2/pods/$1/exec" | jq -r '.stdout // empty' 2>/dev/null)
  case $out in *"run exit"*) break ;; esac
  sleep 30
done
sleep 45
for _ in 1 2 3 4 5; do
  if "$HERE/pod.sh" fetch "$1" "$2"; then "$HERE/pod.sh" terminate "$1" "$3"; exit 0; fi
  sleep 30
done
echo "fetch failed: pod $1 left running for a manual fetch (its own timeout and the watchdog still stop it)"
