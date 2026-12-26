#!/bin/bash
# 16-bit trees on the GPU, reduced against written out in full (what every GPU solve in 16 bits did before), in one build: ISO=0 builds the
# full tree. The sides take turns; the full tree runs twice per round, so its two medians show the machine's noise.
#
# RANGES=narrow: a rainbow tree changes only where the ranges leave cards out (rivers that no hand can tell apart).
#
#   results/sixteen_bit_reduced_2026-12-25/measure.sh PATH [turns|flops|all]
#
# PATH: metal_sub (Mac, native Metal), cc_metal (Mac, CubeCL), cc_cuda, cc_min (Vulkan). BIN: the built cubecl_bench. REPS (5), ITERS (100 on turns,
# 20 on flops), STORAGE (16; f32 for the river step alone against another commit's build), FLOP (flop_real; `flop` is a small one).
# Prints one line per board: ms per iteration (full, full again, reduced), the rows and all bytes on the device in MB.
set -eu
path=${1:?PATH: metal_sub, cc_metal, cc_cuda or cc_min}
what=${2:-all}
BIN=${BIN:-target/release/examples/cubecl_bench}
reps=${REPS:-5}
storage=${STORAGE:-16}
one() { # ISO SPOT BOARD ITERS -> the RESULT line
  ISO=$1 BOARD=$3 "$BIN" "$2" "$4" plain "$storage" "$path" 2> "$dir/err" | grep '^RESULT' ||
    echo "RESULT {\"error\":\"no answer: $(grep -v '^note' "$dir/err" | tail -1 | tr -d '\\"' | cut -c1-200)\"}"
}
get() { sed -n "s/.*\"$1\":\"\{0,1\}\([^,\"}]*\).*/\1/p"; }
median() { sort -g | awk '{ v[NR] = $1 } END { print v[int((NR + 1) / 2)] }'; }
echo "board | full ms | full again ms | reduced ms | full / reduced | rows MB full, reduced | on the device MB full, reduced | gain % full, reduced"
board() { # SPOT BOARD ITERS
  local dir r e
  dir=$(mktemp -d)
  for r in $(seq "$reps"); do
    one 0 "$1" "$2" "$3" >> "$dir/full"
    one 1 "$1" "$2" "$3" >> "$dir/reduced"
    one 0 "$1" "$2" "$3" >> "$dir/again"
  done
  # A tree that does not fit is a result too: which one, and why.
  for r in full reduced; do
    e=$(get error < "$dir/$r" | sort -u)
    [ -z "$e" ] || echo "$2 | $r tree: $e"
  done
  local f a d
  if grep -q '"error":"[^"]' "$dir/full" "$dir/reduced" "$dir/again"; then
    rm -r "$dir"
    return
  fi
  f=$(get ms_per_iter < "$dir/full" | median)
  a=$(get ms_per_iter < "$dir/again" | median)
  d=$(get ms_per_iter < "$dir/reduced" | median)
  echo "$2 | $f | $a | $d | $(awk -v f="$f" -v d="$d" 'BEGIN { printf "%.2f", f / d }') | $(head -1 "$dir/full" | get rows_mb), $(head -1 "$dir/reduced" | get rows_mb) | $(head -1 "$dir/full" | get gpu_mb), $(head -1 "$dir/reduced" | get gpu_mb) | $(head -1 "$dir/full" | get gain_pct), $(head -1 "$dir/reduced" | get gain_pct)"
  rm -r "$dir"
}
# Rainbow, two-tone, two-tone paired suits, monotone.
if [ "$what" != flops ]; then
  for b in ${TURNS:-Ks7d2c5h Kh9h5d2d Ks7s2c4c Kh9h5h2h}; do board "${TURN:-turn_big}" "$b" "${ITERS:-100}"; done
fi
# Rainbow, two-tone, two paired, trips, monotone.
if [ "$what" != turns ]; then
  for b in ${FLOPS:-Ks7d2c Kh9h5d KsKd5h 7c7dAh 7c7d7h Qh7h5h}; do board "${FLOP:-flop_real}" "$b" "${ITERS:-20}"; done
fi
