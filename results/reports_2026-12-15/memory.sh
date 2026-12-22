#!/bin/bash
# Peak RSS of nash runs: name and JSON args per line of $1 ("name|args").
T=${THETA:-target/release/theta}
export THETA_CACHE=off THETA_TUNE=off
while IFS='|' read -r name args; do
  [ -z "$name" ] && continue
  est=$("$T" --json call preflop_memory "{\"nash\":$args}" | snake -c 'import json,sys; d=json.load(sys.stdin); d=d.get("result",d); r=d["ram"]; print(r["needed_bytes"], r["tree_bytes"], r["tables_bytes"])')
  rss=$( { /usr/bin/time -l "$T" --json call nash "$args" >/dev/null; } 2>&1 | awk '/maximum resident/ {print $1}')
  echo "$name est=[$est] rss=$rss"
done < "$1"
