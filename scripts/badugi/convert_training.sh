#!/bin/bash
# Brings a stopped training to the file format of this trainer and proves it: the file it writes, opened and written
# again, must be the same bytes, with the same passes and the same strategy as before. The old file stays as
# state-old.bin until then, and comes back if anything differs.
#
#   scripts/badugi/convert_training.sh TRAINER FOLDER PLAYERS THREADS [BIG_BLINDS]
set -u
T=$1; D=$2; shift 2
sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
fail() { echo "CONVERT FAILED: $1; the old file is back"; mv -f "$D/state-old.bin" "$D/state.bin"; mv -f "$D/strategy-old.bin" "$D/strategy.bin"; exit 1; }
rm -f "$D/state-old.bin" "$D/state-before.bin"
ln "$D/state.bin" "$D/state-old.bin" || exit 1
was=$(head -c 8 "$D/state.bin"); cp "$D/strategy.bin" "$D/strategy-old.bin"; passes=$(sed -E 's/.*"passes":([0-9]+).*/\1/' "$D/game.json")
"$T" "$D" 0 "$@" || fail "it does not open"
one=$(sum "$D/state.bin"); now=$(head -c 8 "$D/state.bin")
"$T" "$D" 0 "$@" || fail "the new file does not open"
two=$(sum "$D/state.bin")
[ "$one" = "$two" ] || fail "opened and written again, it is another file"
[ "$passes" = "$(sed -E 's/.*"passes":([0-9]+).*/\1/' "$D/game.json")" ] || fail "other passes"
# The strategy is rounded from the same sums: but for a few roundings every byte must be the same.
size=$(wc -c < "$D/strategy.bin"); other=$(cmp -l "$D/strategy-old.bin" "$D/strategy.bin" 2>&1 | wc -l)
[ "$((other * 10000))" -lt "$size" ] || fail "$other of $((size)) bytes of the strategy differ"
rm -f "$D/strategy-old.bin"
rm -f "$D/state-before.bin" "$D/state-old.bin"
echo "CONVERTED $was to $now at $passes passes: reopens as the same bytes, $((other)) of $((size)) strategy bytes rounded differently"
