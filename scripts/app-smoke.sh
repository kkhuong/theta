#!/usr/bin/env bash
# Headless smoke of the web app and theta-website (an integrate.sh gate; about 15-25 s):
#   starts `theta-website http` on a free port with a scratch root, then
#     - GET /app/ is the app page, GET /app/js/main.js its entry module, GET /favicon.svg and /api/server answer;
#     - POST /api/range, /api/equity and /api/icm answer with the right numbers (the API the app calls);
#     - a request for another host name is refused (the DNS-rebinding guard);
#     - the app's start page loads in jsdom against that server (results/gui_merge_2026-12-16/smoke, page "home":
#       the route table, the nav, every route loads, no runtime error) and the quick tournament form works (page
#       "tourney": ladders, a GTOW spot file, Solve sends its theta_request) and the first 3-way solve of a new
#       theta folder is saved (page "3way-first") when its node_modules exist;
#   then stops the server. The whole page smoke (`node run.mjs`) stays a manual run.
#
#   scripts/app-smoke.sh [THETA_SERVER_BINARY]     (default: the fast-test build in $CARGO_TARGET_DIR, built if missing)
#   APP_SMOKE_PAGES=all scripts/app-smoke.sh ...   every page of the smoke folder (integrate.sh's web tier and --nightly)
set -euo pipefail
THETA=$(cd "$(dirname "$0")/.." && pwd)
bin=${1:-}
if [ -z "$bin" ]; then
  : "${CARGO_TARGET_DIR:=$THETA/target}"
  (cd "$THETA" && cargo build --profile fast-test -q -p theta-server)
  bin=$CARGO_TARGET_DIR/fast-test/theta-website
fi
work=$(mktemp -d "${TMPDIR:-/tmp}/theta-app-smoke.XXXXXX")
pid=
cleanup() { [ -z "$pid" ] || kill "$pid" 2>/dev/null || true; wait 2>/dev/null || true; rm -rf "$work"; }
trap cleanup EXIT
fails=0
check() { if [ "$2" = ok ]; then echo "   ok: $1"; else echo "   FAIL: $1 ($2)" >&2; fails=$((fails + 1)); fi; }

THETA_THREADS=2 THETA_WEB_DIR="$THETA/crates/theta-server/web" THETA_NO_UPDATE_CHECK=1 \
  "$bin" http --addr 127.0.0.1:0 --root "$work/root" >"$work/server.log" 2>&1 &
pid=$!
url=
for _ in $(seq 1 150); do
  url=$(sed -n 's/^listening on \(http:\/\/[^ ]*\).*/\1/p' "$work/server.log" | head -1)
  [ -n "$url" ] && break
  kill -0 "$pid" 2>/dev/null || { cat "$work/server.log" >&2; echo "app smoke: the server exited" >&2; exit 1; }
  sleep 0.1
done
[ -n "$url" ] || { cat "$work/server.log" >&2; echo "app smoke: the server did not start" >&2; exit 1; }
url=${url%/}
echo "   server $url"

get() { curl -sS --max-time 20 "$url$1"; }
post() { curl -sS --max-time 30 -H 'content-type: application/json' -d "$2" "$url/api/$1"; }
has() { case "$2" in *"$3"*) check "$1" ok ;; *) check "$1" "no '$3' in: $(printf %s "$2" | head -c 160)" ;; esac; }

has "GET /app/ is the app page" "$(get /app/)" "<title>theta</title>"
has "GET /app/js/main.js" "$(get /app/js/main.js)" "import"
has "GET /favicon.svg" "$(get /favicon.svg)" "<svg"
has "GET /api/server" "$(get /api/server)" '"version"'
has "range: AA, KK is 12 combos" "$(post range '{"range":"AA, KK"}')" '"combos":12'
has "equity: AA against KK is 81.9%" "$(post equity '{"hero":"AA","villain":"KK"}')" '"equity":0.819'
has "icm: equal stacks share equally" "$(post icm '{"stacks":[100,100],"payouts":[60,40]}')" '50'
code=$(curl -s -o /dev/null -w '%{http_code}' --max-time 10 -H 'Host: evil.example' "$url/api/server" || true)
[ "$code" != 200 ] && check "a foreign Host header is refused ($code)" ok || check "a foreign Host header is refused" "answered 200"

smoke=$THETA/results/gui_merge_2026-12-16/smoke
if command -v npm >/dev/null && [ ! -d "$smoke/node_modules/jsdom" ]; then
  (cd "$smoke" && npm install --no-audit --no-fund --silent >/dev/null 2>&1) || true   # jsdom, once (needs the network)
fi
pages="3way-first home tourney"; npages=3
if [ "${APP_SMOKE_PAGES:-}" = all ]; then pages=; npages=$(ls "$smoke/pages" | grep -c '\.mjs$'); fi
if [ -d "$smoke/node_modules/jsdom" ] && command -v node >/dev/null; then
  out=$(cd "$smoke" && SMOKE_SERVER="$url/" node run.mjs $pages 2>&1) || true
  case "$out" in *"all $npages pages passed"*) check "jsdom: ${pages:-every page} ($(printf %s "$out" | grep -o '[0-9]*/[0-9]* checks' | paste -sd ' ' -))" ok ;; *) check "jsdom: the first 3-way solve, the app's start page and Quick MTT" "$(printf %s "$out" | tail -6)" ;; esac
else
  echo "   skipped: the jsdom page (jsdom is not installed in results/gui_merge_2026-12-16/smoke and npm install failed)"
fi

[ $fails = 0 ] || { echo "app smoke: $fails check(s) failed" >&2; exit 1; }
echo "app smoke: pass"
