#!/bin/bash
# The nightly x86_64 measurement of CI's `x86-nightly` job (decided by the owner 2026-12-18: Windows speed is measured in CI, not on
# a rented machine). On one runner, in one job:
#   1. scripts/x86-ab.sh: the portable and the x86-64-v3 builds, the same-bits check first, then scripts/bench.sh ab
#      (the two builds alternate case by case) and the exact compare;
#   2. a large-pages trial on the portable build: the same cases without and with large pages, alternated by round
#      (Linux: transparent huge pages `always`, which needs sudo; Windows: mimalloc's MIMALLOC_ALLOW_LARGE_OS_PAGES=1,
#      which needs the "Lock pages in memory" right: mimalloc says so on stderr when the runner lacks it).
# Shared runners are noisy: only the ratios within this job mean anything, and only over several nights.
#
#   scripts/ci-x86-nightly.sh OUT_DIR [--reps N] [--only a,b]
# Writes OUT_DIR/ab (x86-ab.sh's folder), OUT_DIR/pages_{off,on}, OUT_DIR/summary.md (printed at the end).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT=${1:?OUT_DIR}; shift
REPS=3 ONLY="k72r,turn,river,river2k,treebuild,tables_warm,fgs_ft6_1,mtt150,nash6,mc6_det"
while [ $# -gt 0 ]; do
  case $1 in --reps) REPS=$2; shift ;; --only) ONLY=$2; shift ;; *) echo "unknown option $1" >&2; exit 2 ;; esac
  shift
done
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
export BENCH_ANYTIME=1 BENCH_NO_WAIT=1 BENCH_LOCK="$OUT/.lock"
summary="$OUT/summary.md"
{ echo "# x86_64 nightly ($(date -u +%F), $(uname -s), commit $(git -C "$ROOT" rev-parse --short HEAD))"; echo; } > "$summary"

echo "== 1. x86-64-v3 against the portable build"
if "$ROOT/scripts/x86-ab.sh" "$OUT/ab" --reps "$REPS" --only "$ONLY"; then ab=ok; else ab=failed; fi
warnings() { # DIR...: the speed / memory warnings of a compare, for the top of the summary
  grep -h "WARN-" "$@" 2>/dev/null | sed 's/^/  /'
}
warn_lines=$(warnings "$OUT/ab/compare_exact.txt")
{ echo "## x86-64-v3 vs portable ($ab)"; echo
  if [ "$ab" = failed ]; then echo "**FAILED: an answer changed (or a build / same-bits step failed). See below.**"; echo; fi
  if [ -n "$warn_lines" ]; then echo "**WARNING: speed or memory worse (not a failure):**"; echo; echo '```'; echo "$warn_lines"; echo '```'; echo; fi
  echo '```'; cat "$OUT/ab/same_bits.txt" 2>/dev/null | tail -3
  cat "$OUT/ab/compare_exact.txt" 2>/dev/null; echo '```'; echo; } >> "$summary"

echo "== 2. large pages on the portable build"
BASE=$(sed -n 's/^BASE=//p' "$OUT/ab/dirs.txt" 2>/dev/null | tail -1)
[ -n "$BASE" ] || BASE=$(ls -d "$ROOT"/target/*/release 2>/dev/null | head -1)
pages_on() { # CMD...: run CMD with large pages on
  case "$(uname -s)" in
    Linux) "$@" ;;  # THP is switched on around the call (below)
    *) MIMALLOC_ALLOW_LARGE_OS_PAGES=1 MIMALLOC_VERBOSE=1 "$@" ;;
  esac
}
thp() { [ -w /sys/kernel/mm/transparent_hugepage/enabled ] || command -v sudo > /dev/null || return 1
  echo "$1" | sudo tee /sys/kernel/mm/transparent_hugepage/enabled > /dev/null; }
THP_BEFORE=$(cat /sys/kernel/mm/transparent_hugepage/enabled 2>/dev/null | grep -o '\[[a-z]*\]' | tr -d '[]')
for r in $(seq 1 "$REPS"); do
  [ "$(uname -s)" = Linux ] && thp "${THP_BEFORE:-madvise}"
  "$ROOT/scripts/bench.sh" run "$BASE" "$OUT/pages_off" --reps 1 --only "$ONLY" > /dev/null 2>> "$OUT/pages.log"
  [ "$(uname -s)" = Linux ] && thp always
  pages_on "$ROOT/scripts/bench.sh" run "$BASE" "$OUT/pages_on" --reps 1 --only "$ONLY" > /dev/null 2>> "$OUT/pages.log"
done
[ "$(uname -s)" = Linux ] && thp "${THP_BEFORE:-madvise}"
grep -i "large\|huge\|lock pages\|privilege" "$OUT/pages.log" | sort -u | head -5 > "$OUT/pages_notes.txt"
{ echo "## Large pages (portable build; Linux THP always vs ${THP_BEFORE:-?}; Windows mimalloc large OS pages)"; echo
  echo '```'; "$ROOT/scripts/bench.sh" compare --warn-perf "$OUT/pages_off" "$OUT/pages_on" 2>&1 | tail -25; cat "$OUT/pages_notes.txt"; echo '```'
} >> "$summary"
cat "$summary"
[ $ab = ok ]
