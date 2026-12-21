#!/bin/bash
# Before/after of the three wgpu fixes (results/gpu_wgpu_fixes_2026-12-20). Run under the benchmark lock:
#   scripts/bench.sh lock --quiet -- bash results/gpu_wgpu_fixes_2026-12-20/run.sh BASE_BIN NEW_BIN OUT_DIR [REPS]
# BASE_BIN: examples/wgpu_vs_metal from main before the fixes (05fdc83); NEW_BIN: the same with the three fixes.
# Variants (wgpu unless named): base = main; copies = NEW with THETA_WGPU_MATH=fast THETA_WGPU_CHECKED=1 (only the
# copy changes); safe = NEW with THETA_WGPU_CHECKED=1 (copies + IEEE math); new = NEW as shipped (+ unchecked);
# metal_sub / metal_bf / cpu from BASE for reference. Every run a fresh process under /usr/bin/time -l, the order
# rotated each repeat; then one BUILDS=1 pass per case and variant for peak memory.
set -uo pipefail
BASE=$1 NEW=$2 OUT=$3 REPS=${4:-3}
mkdir -p "$OUT"
TSV=$OUT/runs.tsv
echo -e "pass\tcase\trep\tvariant\trss_bytes\tfootprint_bytes\tresult" > "$TSV"
variants="cpu metal_sub metal_bf base copies safe new"
cases=(
  "river_polar 5000 plain f32" "river 1000 plain f32" "river 1000 plain li" "river_big 300 plain f32"
  "river_wide 300 plain f32" "turn 200 plain f32" "turn 200 plain li" "flop 20 plain f32" "flop 20 plain li"
)
one() { # pass case rep variant [env...]
  local pass=$1 c=$2 rep=$3 v=$4; shift 4
  local bin=$NEW path=wgpu env=()
  case $v in
    cpu|metal_sub|metal_bf) bin=$BASE path=$v ;;
    base) bin=$BASE ;;
    copies) env=(THETA_WGPU_MATH=fast THETA_WGPU_CHECKED=1) ;;
    safe) env=(THETA_WGPU_CHECKED=1) ;;
  esac
  local log; log=$(mktemp)
  env ${env[@]+"${env[@]}"} "$@" /usr/bin/time -l "$bin" $c "$path" > "$log" 2>&1
  local res rss fp
  res=$(grep '^RESULT ' "$log" | sed 's/^RESULT //')
  [ -n "$res" ] || res="{\"error\":\"crash: $(tail -3 "$log" | tr '\n\t"' '   ')\"}"
  rss=$(awk '/maximum resident set size/ {print $1}' "$log")
  fp=$(awk '/peak memory footprint/ {print $1}' "$log")
  echo -e "$pass\t$c\t$rep\t$v\t$rss\t$fp\t$res" >> "$TSV"
  rm -f "$log"
}
[ -n "${CASES:-}" ] && IFS=';' read -r -a cases <<< "$CASES"
read -r -a arr <<< "$variants"
n=${#arr[@]}
for c in "${cases[@]}"; do
  for rep in $(seq 1 "$REPS"); do
    for k in $(seq 0 $((n - 1))); do
      one time "$c" "$rep" "${arr[$(( (k + rep - 1) % n ))]}"
    done
  done
  for v in $variants; do one memory "$c" 1 "$v" BUILDS=1; done
  echo "$(date +%H:%M:%S) done: $c" >&2
done
