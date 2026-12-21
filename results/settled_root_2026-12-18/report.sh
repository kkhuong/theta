#!/usr/bin/env bash
# The quick report on GTO Wizard's six library flops of the 40bb BTN vs BB spot (spot.sn), with the old stopping
# rule (settle false: the accuracy target alone) or the new one (the default: the target and the settled root).
# Usage: report.sh THETA_BIN OUT_DIR old|new|auto THREADS [KEY=JSON ...]   (extra keys go into the spot)
# auto: the report's own cap (no max_iterations: until settled, the safety cap) and its default IP raise against a
# lead; old / new keep max_iterations 300 and the spot's tree as given (lead_raise "").
set -euo pipefail
bin=$1 out=$2 rule=$3 threads=$4
shift 4
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
spot="$out/spot_$rule.json"
if [ "$rule" = old ]; then set -- settle=false "$@"; fi
if [ "$rule" = auto ]; then set -- max_iterations=null "$@"; fi
snake "$here/spot.sn" "$spot" 1.5 300 "$@" >/dev/null
snake -c '
import json, sys
spot = json.load(open(sys.argv[1]))
req = {"spot": spot, "flops": ["Ks7d2c", "Ah9d4c", "Qs8s3s", "QsQd5c", "Th9h6c", "6d5c4h"], "threads": int(sys.argv[2]), "refresh": True}
if sys.argv[4] != "auto":
    req["lead_raise"] = ""
json.dump(req, open(sys.argv[3], "w"))' "$spot" "$threads" "$out/req_$rule.json" "$rule"
start=$(date +%s)
THETA_CACHE=off "$bin" call postflop_report @"$out/req_$rule.json" --json > "$out/report_$rule.json" 2> "$out/report_$rule.log"
echo "$rule $(( $(date +%s) - start )) s"
