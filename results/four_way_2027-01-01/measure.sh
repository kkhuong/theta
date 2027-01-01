#!/usr/bin/env bash
# Medians of RUNS whole runs of `multiway_profile` (release): measure.sh PROGRAM "SPOT ITERATIONS THREADS" ...
# A line per case: spot, iterations, threads, seconds of the iterations (median, lowest, highest), largest gain in % of the pot.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
program=$1; shift
export THETA_TUNE=off
for case in "$@"; do
  read -r spot iterations threads <<<"$case"
  for _ in $(seq "${RUNS:-5}"); do "$program" "$here/spots/$spot.json" "$iterations" "$threads" times; done |
    awk -v name="$case" '
      /^iterations/ { sub(/.*all /, ""); t[++n] = $1 + 0 }
      /^exploitability/ { sub(/.*gain \[/, ""); sub(/\].*/, ""); split($0, g, ", "); top = 0; for (i in g) if (g[i] + 0 > top) top = g[i] + 0 }
      END { for (i = 1; i <= n; i++) for (j = i + 1; j <= n; j++) if (t[j] < t[i]) { x = t[i]; t[i] = t[j]; t[j] = x }
            printf "%-32s %9.4f s (%.4f-%.4f)  gain %.3f %%\n", name, t[int((n + 1) / 2)], t[1], t[n], top / 20 * 100 }'
done
