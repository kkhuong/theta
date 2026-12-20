#!/usr/bin/env bash
# The desktop app's saving and opening, checked in the real window (check-files.js drives it).
#
#   crates/theta-desktop/check-files.sh THETA_BIN [DESKTOP_BIN] [OUT_DIR]
#
# THETA_BIN: the theta command (it solves the small postflop tree the check opens). DESKTOP_BIN: the
# desktop program (default target/release/theta-desktop here; the app bundle's
# theta.app/Contents/MacOS/theta-desktop works too). OUT_DIR (default a new temporary folder): the
# server's root, the Sims folder and the "outside" folder the answered panels point to; the report is
# OUT_DIR/root/desktop-files-report.json. Prints the report's steps; exits 1 when one failed.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
theta=${1:?usage: check-files.sh THETA_BIN [DESKTOP_BIN] [OUT_DIR]}
desktop=${2:-$here/target/release/theta-desktop}
out=${3:-$(mktemp -d "${TMPDIR:-/tmp}/theta-desktop-files.XXXXXX")}
mkdir -p "$out/root" "$out/sims" "$out/outside"
out=$(cd "$out" && pwd -P)
rm -f "$out/root/desktop-files-report.json" "$out/desktop.json" "$out"/outside/*

# A small turn tree, as if double-clicked: named on the command line.
"$theta" --json call postflop_solve "{\"board\":\"Ks7s2h5h\",\"pot\":100,\"stack\":200,\"oop_range\":\"AA,KK,QQ,AK,K7s,76s\",\"ip_range\":\"QQ-22,AQ,AJ,KJ\",\"bets\":{\"turn\":{\"bet\":[50]},\"river\":{\"bet\":[75]}},\"max_iterations\":40,\"accuracy\":0,\"save\":\"$out/opened.theta\"}" >/dev/null
cat > "$out/answers.json" <<EOF
["$out/outside/tree-saved.theta", "$out/outside/tree-saved.theta", "$out/outside/report-saved.theta", null]
EOF

THETA_DESKTOP_WORKSPACE="$out/root" THETA_SIMS_DIR="$out/sims" THETA_DESKTOP_CONFIG="$out/desktop.json" THETA_DESKTOP_PANEL_ANSWERS="$out/answers.json" \
  THETA_DESKTOP_SCRIPT="$here/check-files.js" THETA_NO_UPDATE_CHECK=1 "$desktop" "$out/opened.theta" &
pid=$!
# The script closes the window when it is done; at most 3 minutes.
for _ in $(seq 1 180); do
  kill -0 "$pid" 2>/dev/null || break
  sleep 1
done
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

report="$out/root/desktop-files-report.json"
[ -f "$report" ] || { echo "no report: the page script did not run ($report)"; exit 1; }
snake - "$report" <<'PY'
import json, sys
log = json.load(open(sys.argv[1]))
bad = 0
for s in log["steps"]:
    print(("ok    " if s["ok"] else "FAIL  ") + s["name"] + ("" if s["ok"] else "  " + s.get("error", "")))
    bad += not s["ok"]
if log.get("failed"):
    print("FAIL  script:", log["failed"]); bad += 1
if log.get("pageError"):
    print("page error:", log["pageError"])
if not log.get("closing"):
    print("FAIL  the script did not finish"); bad += 1
print(f"{len(log['steps']) - bad} of {len(log['steps'])} steps passed; report {sys.argv[1]}")
sys.exit(1 if bad else 0)
PY
