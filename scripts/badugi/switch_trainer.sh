#!/bin/bash
# Hands a running training to a newer trainer, right after its next save (convert_training.sh has the proof).
#
#   scripts/badugi/switch_trainer.sh PID OLD_TRAINER NEW_TRAINER FOLDER END_SECONDS PLAYERS THREADS [BIG_BLINDS]
#
# PID: the running trainer. END_SECONDS: when it was to end, as `date +%s` counts. If the new trainer cannot take over,
# the old one goes on from the same save.
set -u
# A trainer that ended but whose parent has not noticed yet still answers `kill -0`.
running() { case "$(ps -o stat= -p "$1" 2>/dev/null || sed -n 's/^State:[[:space:]]*//p' "/proc/$1/status" 2>/dev/null)" in ''|Z*) return 1 ;; esac; }
PID=$1; OLD=$2; NEW=$3; D=$4; END=$5; shift 5
here=$(cd "$(dirname "$0")" && pwd)
was=$(cksum < "$D/game.json" 2>/dev/null)
echo "$(date -u +%H:%M) waiting for the next save"
# game.json is written last.
while [ "$(cksum < "$D/game.json" 2>/dev/null)" = "$was" ]; do running "$PID" || { echo "the trainer is gone"; exit 1; }; sleep 2; done
kill "$PID"; while running "$PID"; do sleep 1; done
T=$NEW; bash "$here/convert_training.sh" "$NEW" "$D" "$@" || T=$OLD
hours=$(awk -v e="$END" -v n="$(date +%s)" 'BEGIN { printf "%.3f", (e - n) / 3600 }')
echo "$(date -u +%H:%M) goes on for $hours hours with $T"
"$T" "$D" "$hours" "$@" >> "$D/log.txt" 2>&1
