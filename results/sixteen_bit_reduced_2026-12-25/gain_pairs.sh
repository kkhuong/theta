#!/bin/bash
# Does the reduced 16-bit tree lose gain on this device, or is it the noise of the last bit? Eight copies of each turn, their pots a few millionths apart
# (1000 * (1 + k * 0.000002)), solved on the full tree and on the reduced one: the gain after 100 iterations, the iterations to 0.3 % of the pot and their time.
#
#   results/sixteen_bit_reduced_2026-12-25/gain_pairs.sh PATH
#
# PATH: metal_sub (Mac, native Metal), cc_metal (Mac, CubeCL), cc_cuda, cc_min (Vulkan), cpu. BIN: the built cubecl_bench. TURNS, COPIES (8), TARGET (0.3).
# A loss counts as real where the reduced tree is worse in 7 of the 8 pairs of a turn (by chance: 9 in 256). Exits 1 where a solve gave no answer.
set -eu
path=${1:?PATH: metal_sub, cc_metal, cc_cuda, cc_min or cpu}
BIN=${BIN:-target/release/examples/cubecl_bench}
copies=${COPIES:-8}
export TARGET=${TARGET:-0.3}
one() { # ISO BOARD K -> gain, iterations to the target, milliseconds to it
  POT=$(awk -v k="$3" 'BEGIN { printf "%.6f", 1000 * (1 + k * 0.000002) }') ISO=$1 BOARD=$2 "$BIN" turn_big 100 plain 16 "$path" 2> /dev/null |
    sed -n 's/^RESULT.*"gain_pct":\([0-9.]*\),"target_iterations":\([0-9]*\),"target_ms":\([0-9.]*\),.*"error":"".*/\1 \2 \3/p'
}
rows=$(mktemp)
trap 'rm -f "$rows"' EXIT
echo "board | copy | gain % after 100: full, reduced | iterations to $TARGET %: full, reduced | seconds to it: full, reduced"
for b in ${TURNS:-Ks7s2c4c Kh9h5d2d Kh9h5h2h}; do
  : > "$rows"
  for k in $(seq 0 $((copies - 1))); do
    f=$(one 0 "$b" "$k")
    r=$(one 1 "$b" "$k")
    if [ -z "$f" ] || [ -z "$r" ]; then
      echo "$b | $k | no answer (full: ${f:-none}; reduced: ${r:-none})"
      exit 1
    fi
    echo "$f $r" >> "$rows"
    echo "$f $r" | awk -v b="$b" -v k="$k" '{ printf "%s | %s | %.4f, %.4f | %d, %d | %.2f, %.2f\n", b, k, $1, $4, $2, $5, $3 / 1000, $6 / 1000 }'
  done
  awk -v b="$b" '{ f += $1; r += $4; nf += $2; nr += $5; tf += $3; tr += $6; worse += $4 > $1; better += $4 < $1; d = $4 / $1 - 1; s += d; q += d * d;
      if (NR == 1 || $1 < lo) lo = $1; if ($1 > hi) hi = $1 }
    END { m = s / NR; sd = NR > 1 ? sqrt((q - NR * m * m) / (NR - 1)) : 0
      printf "%s | all %d | reduced worse in %d, better in %d; mean gain %.4f, %.4f (%+.2f %%, pairs spread %.2f %%, the full tree alone %.4f to %.4f) | mean iterations %.1f, %.1f | mean seconds %.2f, %.2f\n",
        b, NR, worse, better, f / NR, r / NR, 100 * m, 100 * sd, lo, hi, nf / NR, nr / NR, tf / NR / 1000, tr / NR / 1000 }' "$rows"
done
