#!/bin/bash
# wgpu-on-Metal vs native Metal (results/gpu_wgpu_vs_metal_2026-12-20). Run under the benchmark lock:
#   scripts/bench.sh lock --quiet -- bash results/gpu_wgpu_vs_metal_2026-12-20/run.sh BASE_BIN PROTO_BIN OUT_DIR [REPS]
# BASE_BIN: the wgpu_vs_metal example from main (release, --features gpu,gpu-wgpu). PROTO_BIN: the same with
# proto.patch applied (THETA_WGPU_MATH, THETA_WGPU_UNCHECKED toggles; wgpu-hal patched as wgpu-hal-math.patch).
# Every run is its own process under /usr/bin/time -l; for each case and repeat the variants run in a rotated order
# (so load hits them alike). Then one BUILDS=1 pass per case and variant for peak memory.
set -uo pipefail
BASE=$1 PROTO=$2 OUT=$3 REPS=${4:-3}
mkdir -p "$OUT"
TSV=$OUT/runs.tsv
echo -e "pass\tcase\trep\tvariant\trss_bytes\tfootprint_bytes\tresult" > "$TSV"
variants_full="cpu metal_sub metal_bf wgpu wgpu_safe wgpu_unchk wgpu_safe_unchk"
variants_compact="cpu metal_sub metal_bf wgpu"
variants_exact="cpu metal_bf metal_sub wgpu"
cases=(
  "river_polar 5000 plain f32" "river_polar 5000 icm f32" "river_polar 5000 plain li"
  "river 1000 plain f32" "river 1000 icm f32" "river 1000 plain li"
  "river_big 300 plain f32" "river_big 300 icm f32" "river_big 300 plain li"
  "river_wide 300 plain f32" "river_wide 300 icm f32" "river_wide 300 plain li"
  "turn 200 plain f32" "turn 200 icm f32" "turn 200 plain li"
  "flop 20 plain f32" "flop 20 plain li"
  "river 1000 plain compact" "turn 200 plain compact" "flop 20 plain compact"
  "river 1000 exact f32" "turn 200 exact f32"
)
one() { # pass case rep variant [env...]
  local pass=$1 c=$2 rep=$3 v=$4; shift 4
  local bin=$BASE path=$v env=()
  case $v in
    wgpu_safe) bin=$PROTO path=wgpu env=(THETA_WGPU_MATH=safe) ;;
    wgpu_unchk) bin=$PROTO path=wgpu env=(THETA_WGPU_UNCHECKED=1) ;;
    wgpu_safe_unchk) bin=$PROTO path=wgpu env=(THETA_WGPU_MATH=safe THETA_WGPU_UNCHECKED=1) ;;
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
[ -n "${CASES:-}" ] && IFS=';' read -r -a cases <<< "$CASES"  # smoke runs: CASES="river 50 plain f32;..."
for c in "${cases[@]}"; do
  case $c in *compact*) vs=$variants_compact ;; *exact*) vs=$variants_exact ;; *) vs=$variants_full ;; esac
  read -r -a arr <<< "$vs"
  n=${#arr[@]}
  for rep in $(seq 1 "$REPS"); do
    for k in $(seq 0 $((n - 1))); do
      v=${arr[$(( (k + rep - 1) % n ))]}
      one time "$c" "$rep" "$v"
    done
  done
  for v in $vs; do one memory "$c" 1 "$v" BUILDS=1; done
  echo "$(date +%H:%M:%S) done: $c" >&2
done
