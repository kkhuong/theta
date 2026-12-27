#!/usr/bin/env bash
# Tests of the data pod's guards (scripts/gpu-cloud/datagen_pod.sh): low memory stops it (exit 10) before any build,
# enough memory passes and plans --stop-at three minutes before the pod's minutes end. No network, no token.
#   bash scripts/datagen/test_pod_guards.sh
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
POD="$HERE/../gpu-cloud/datagen_pod.sh"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
FAILS=0
ok() { echo "ok   $*"; }
bad() { echo "FAIL $*"; FAILS=$((FAILS + 1)); }
for v in MIX BLOCK SLOT OF; do
  out=$(env THETA_DATAGEN_MIX=1 THETA_DATAGEN_BLOCK=1 THETA_DATAGEN_SLOT=0 THETA_DATAGEN_OF=2 "THETA_DATAGEN_$v=" THETA_DATAGEN_PLAN_ONLY=1 bash "$POD" 2>&1); code=$?
  case "$code $out" in 11*"THETA_DATAGEN_$v must be a number"*) ok "no $v: refused" ;; *) bad "no $v: exit $code: $out" ;; esac
done
export THETA_DATAGEN_MIX=1 THETA_DATAGEN_BLOCK=1 THETA_DATAGEN_SLOT=0 THETA_DATAGEN_OF=2
printf 'MemTotal: 64000000 kB\nMemAvailable:    2097152 kB\n' > "$T/low"
printf 'MemTotal: 64000000 kB\nMemAvailable:   33554432 kB\n' > "$T/high"
printf 'MemTotal: 64000000 kB\n' > "$T/none"
out=$(THETA_DATAGEN_MEMINFO="$T/low" THETA_DATAGEN_PLAN_ONLY=1 bash "$POD" 2>&1); code=$?
[ "$code" = 10 ] && ok "low memory exits 10" || bad "low memory: exit $code: $out"
case $out in *"FAIL memory guard"*) ok "low memory says why" ;; *) bad "low memory message: $out" ;; esac
out=$(THETA_DATAGEN_MEMINFO="$T/none" THETA_DATAGEN_PLAN_ONLY=1 bash "$POD" 2>&1); code=$?
[ "$code" = 10 ] && ok "unreadable memory exits 10" || bad "unreadable memory: exit $code"
now=$(date +%s)
out=$(THETA_DATAGEN_MEMINFO="$T/high" THETA_DATAGEN_PLAN_ONLY=1 THETA_BENCH_MINUTES=60 bash "$POD" 2>&1); code=$?
[ "$code" = 0 ] && ok "enough memory passes" || bad "high memory: exit $code: $out"
stop=$(printf '%s\n' "$out" | sed -n 's/^PLAN stop-at: //p')
if [ -n "$stop" ] && [ "$stop" -ge $((now + 57 * 60 - 5)) ] && [ "$stop" -le $((now + 57 * 60 + 30)) ]; then ok "stop-at is 57 minutes out"; else bad "stop-at $stop"; fi
out=$(THETA_DATAGEN_MEMINFO="$T/high" THETA_DATAGEN_PLAN_ONLY=1 bash "$POD" 2>&1)
case $out in *"PLAN stop-at: none"*) ok "no minutes, no stop-at" ;; *) bad "plan without minutes: $out" ;; esac
case $out in *hf_*) bad "a token-like string in the output" ;; *) ok "no token in the output" ;; esac
[ "$FAILS" = 0 ] && echo "ALL PASS" || { echo "$FAILS failed"; exit 1; }
