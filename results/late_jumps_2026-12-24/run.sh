#!/usr/bin/env bash
# Runs the job list on stdin (one late_jumps argument line each), J at a time with T threads each, into OUT.jsonl.
# Jobs already in OUT are skipped.   run.sh BINARY OUT.jsonl J T < jobs
set -euo pipefail
bin=$1 out=$2 j=$3; export RAYON_NUM_THREADS=$4
touch "$out"
one() {
  read -r kind board behind mode extra its every <<<"$3"
  grep -qF "\"kind\":\"$kind\",\"board\":\"$board\",\"behind\":$behind,\"mode\":\"$mode\",\"extra\":\"$extra\"" "$2" && return 0
  r=$("$1" $3) && (flock 9; echo "$r" >>"$2") 9>"$2.lock" || echo "FAILED $3" >&2
}
export -f one
xargs -d '\n' -P "$j" -I{} bash -c 'one "$@"' _ "$bin" "$out" {}
rm -f "$out.lock"
