#!/bin/bash
# Do two builds of theta compute the same bits? Runs the same solves with the programs of DIR_A and DIR_B and
# compares their answers byte for byte, timings and memory readings left out (cross-platform phase 1, 2026-12-18).
#
#   scripts/same-bits.sh DIR_A DIR_B          e.g. target/x86_64-unknown-linux-gnu/release and its x86-64-v3/
#   SAME_BITS_KEEP=DIR scripts/same-bits.sh ...   keep every output in DIR (default: a temporary folder, removed)
#
# Each DIR holds `theta` and `theta-upi` (`.exe` on Windows). Used by scripts/build-x86-v3.sh and scripts/x86-ab.sh
# (the x86-64-v3 build against the baseline) and by scripts/build-native.sh --check (target-cpu=native). Rust does
# not contract a*b+c into a fused multiply-add or reorder float sums, and `mul_add` is exactly rounded in hardware
# and in the C library alike, so builds of one source for one OS must agree; a difference is a bug to report, never
# noise. Run the two builds on the same machine (the C library's exp / pow may differ between machines).
#
# The cases cover every model and storage of the solvers, with fixed threads (4), seeds and iteration counts:
#   preflop (`theta call nash`): chip EV, ICM, MTT ICM (DE-ICM and HRC's method), FGS, Monte Carlo (1 thread, seed);
#   postflop (`theta call postflop_solve`): a turn in f32, 16-bit and compact storage, a river under ICM, a small
#     flop (rayon split across the turn cards);
#   theta-upi (Pio's commands): the turn and river golden scripts of crates/theta-pio/tests/golden under every
#     algorithm (v4_large and v4_small are Pio's arithmetic with its fused multiply-adds).
# Prints one line per case and exits 0 when every case agrees, 1 otherwise (2: a program is missing).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -eq 2 ] || { sed -n '2,/^set /p' "$0" | grep '^#'; exit 2; }
A="$(cd "$1" && pwd)" B="$(cd "$2" && pwd)" || exit 2
EXE=""; case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) EXE=.exe ;; esac
# Git Bash on Windows: the programs are native and take C:/... paths, not /tmp/...
native() { if [ -n "$EXE" ] && command -v cygpath > /dev/null; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }
for d in "$A" "$B"; do for p in theta theta-upi; do
  [ -x "$d/$p$EXE" ] || { echo "same-bits.sh: $d/$p$EXE not found" >&2; exit 2; }
done; done
# The first Python that runs: Windows puts a `python3` on the PATH that only opens the Store.
# (Not inside ${..:-$(..)}: macOS's bash 3.2 does not parse a loop there.)
PY=${BENCH_PYTHON:-}
if [ -z "$PY" ]; then for p in snake python3 python; do if "$p" -c '' 2> /dev/null; then PY=$p; break; fi; done; fi
[ -n "$PY" ] || { echo "same-bits.sh: needs Python (snake, python3 or python) to compare the JSON answers" >&2; exit 2; }

W="${SAME_BITS_KEEP:-$(mktemp -d)}"; mkdir -p "$W"
[ -n "${SAME_BITS_KEEP:-}" ] || trap 'rm -rf "$W"' EXIT
export THETA_DATA_DIR="${THETA_DATA_DIR:-$(native "$ROOT/crates/theta-preflop/data")}"
export THETA_CACHE=off THETA_TUNE=off THETA_THREADS=4 THETA_MEMORY_MB=4096
unset THETA_COMPAT
# Each build runs itself: a baseline build would otherwise start the x86-64-v3 copy next to it (the default since
# 2026-12-20, crates/theta-runtime/src/x86_level.rs), and the two sides would be the same program.
export THETA_X86_LEVEL=baseline

# Preflop: the cases of build-native.sh (one sampling thread, so each run repeats itself).
TREE='{"type":"general","sizes_open_others":"2bb","sizes_open_bu":"2bb","sizes_open_sb":"3bb","sizes_open_bb":"3bb","allowed_flats_per_raise":[0,1,1,0,0],"allow_sb_complete":true}'
OTHERS="$(printf '28.4,%.0s' $(seq 1 120))"; OTHERS="[${OTHERS%,}]"
PAY="$(for i in $(seq 1 60); do printf '%s,' $((1000 / i)); done)"; PAY="[${PAY%,}]"
SIX='"stacks":[20,14,30,9,25,18],"big_blind":1,"small_blind":0.5,"ante":1,"ante_type":"bb_ante_first","tree":'"$TREE"
MC='"engine":"monte_carlo","postflop":{"type":"basic"},"threads":1,"seed":3,"iterations":20000'
echo "{$SIX,$MC}" > "$W/nash_cev.json"
echo "{$SIX,\"equity\":{\"model\":\"icm\",\"payouts\":[50,30,20]},$MC}" > "$W/nash_icm.json"
echo "{$SIX,\"equity\":{\"model\":\"mtt_icm\",\"payouts\":$PAY,\"other_stacks\":$OTHERS},$MC}" > "$W/nash_mtt_de.json"
echo "{$SIX,\"equity\":{\"model\":\"mtt_icm\",\"payouts\":$PAY,\"other_stacks\":$OTHERS,\"method\":\"hrc\"},\"iterations\":40}" > "$W/nash_mtt_hrc.json"
echo "{\"stacks\":[30,18,45,12,25],\"big_blind\":1,\"small_blind\":0.5,\"ante\":1,\"ante_type\":\"bb_ante_first\",\"tree\":$TREE,\"equity\":{\"model\":\"fgs\",\"payouts\":[50,30,20,10,5],\"depth\":1},\"iterations\":30}" > "$W/nash_fgs.json"

# Postflop: fixed iteration counts (accuracy 0 never stops early), no ante (the pot is dead money).
TURN='"board":"KcQd7h4s","pot":100,"stack":150,"oop_range":"KK,QQ,AK,AQ,65s,T9s,JTs,77,44","ip_range":"QQ,JJ,AQ,KQ,98s,A7s,TT","bets":{"turn":{"bet":"75","raise":"100"},"river":{"bet":"100","raise":""}},"accuracy":0,"max_iterations":60,"threads":4,"memory_mb":4096'
echo "{$TURN,\"storage\":\"f32\"}" > "$W/postflop_turn_f32.json"
echo "{$TURN,\"storage\":\"16bit\"}" > "$W/postflop_turn_16bit.json"
echo "{$TURN,\"storage\":\"compact\",\"low_memory\":true}" > "$W/postflop_turn_compact.json"
echo '{"board":"Ks9d5c2h2d","pot":20,"stack":40,"oop_range":"AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s","ip_range":"AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s","bets":{"river":{"bet":"50,100","raise":"100"}},"equity":{"model":"icm","payouts":[50,30,20]},"table":{"stacks":[40,40],"other_stacks":[60]},"accuracy":0,"max_iterations":200,"threads":4,"storage":"f32","memory_mb":4096}' > "$W/postflop_river_icm.json"
echo '{"board":"Kh7d2c","pot":20,"stack":60,"oop_range":"AA,KK,AK,KQ,77,22,A7s,QJs","ip_range":"QQ,JJ,AQ,KJ,T9s,87s,A5s","bets":{"flop":{"bet":"75","raise":""},"turn":{"bet":"75","raise":""},"river":{"bet":"75","raise":""}},"accuracy":0,"max_iterations":8,"threads":4,"storage":"f32","memory_mb":4096}' > "$W/postflop_flop_f32.json"

# The JSON answer without what changes from run to run (timings, memory readings, session ids).
norm_json() {
  "$PY" - "$1" <<'EOF'
import json, re, sys
# Substrings and whole keys that vary by nature (not "rate": it is in "strategy").
SKIP = ("elapsed", "_ms", "seconds", "time", "session", "speed", "est_", "memory", "rss", "footprint", "allocated")
EXACT = ("build_s", "solve_s", "total_s", "save_s", "load_s", "id", "ms", "created", "updated", "handle", "ram_bytes", "rate")
def strip(v):
    if isinstance(v, dict):
        return {k: strip(x) for k, x in v.items() if k not in EXACT and not any(s in k for s in SKIP)}
    if isinstance(v, list):
        return [strip(x) for x in v]
    return v
sys.stdout.reconfigure(encoding="utf-8", newline="\n")  # Windows: cp1252 and "\r\n" otherwise
text = open(sys.argv[1], encoding="utf-8").read()
try:
    print(json.dumps(strip(json.loads(text)), sort_keys=True, indent=0))
except ValueError:
    print(text)
EOF
}
# theta-upi's replies without timing and memory lines.
norm_upi() { grep -viE 'time|second|\bms\b|speed|memory|elapsed' "$1"; }

same=1
check() { # NAME: compares $W/NAME.a and $W/NAME.b (normalised)
  local n=$1
  if [ ! -s "$W/$n.a" ] || [ ! -s "$W/$n.b" ]; then echo "  $n: NO OUTPUT (see $W/$n.a, $n.b)"; same=0; return; fi
  if cmp -s "$W/$n.a" "$W/$n.b"; then echo "  $n: same"; else
    echo "  $n: DIFFERENT"; diff "$W/$n.a" "$W/$n.b" | head -6 | sed 's/^/      /'; same=0; fi
}

echo "same-bits: A=$A"
echo "           B=$B"
for f in "$W"/nash_*.json "$W"/postflop_*.json; do
  n=$(basename "$f" .json); op=${n%%_*}; [ "$op" = postflop ] && op=postflop_solve
  for s in a b; do
    d=$A; [ $s = b ] && d=$B
    THETA_TABLE_CACHE_DIR="$(native "$W/tables.$s")" "$d/theta$EXE" --json call "$op" "@$(native "$f")" > "$W/$n.$s.raw" 2> "$W/$n.$s.err"
    norm_json "$W/$n.$s.raw" > "$W/$n.$s"
  done
  check "$n"
done
for script in turn river; do
  for alg in auto v4_large v4_small pio_cfr original_pio; do
    n="upi_${script}_$alg"
    for s in a b; do
      d=$A; [ $s = b ] && d=$B
      mkdir -p "$W/upi.$s.$n"; tmp=$(native "$W/upi.$s.$n")
      # In its temporary folder: `show_regrets` under pio_cfr appends ./output.txt, as Pio does.
      sed -e "s/{ALG}/$alg/g" -e "s|{TMP}|$tmp|g" "$ROOT/crates/theta-pio/tests/golden/$script.upi" | grep -v '^#' \
        | (cd "$W/upi.$s.$n" && "$d/theta-upi$EXE") > "$W/$n.$s.raw" 2> "$W/$n.$s.err"
      norm_upi "$W/$n.$s.raw" | sed "s|$tmp|{TMP}|g" | tr -d '\r' > "$W/$n.$s"
    done
    check "$n"
  done
done
if [ $same = 1 ]; then echo "same-bits: every answer is the same"; exit 0; fi
echo "same-bits: answers DIFFER (outputs in $W${SAME_BITS_KEEP:+, kept})"
exit 1
