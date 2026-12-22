#!/usr/bin/env bash
# Deploys the fleet page (datagen/space + datagen/mixes.json) to the Hugging Face static Space kkhuong/theta-fleet
# (hard-coded: the token is an account-wide write token, so no other target is ever accepted) in one commit. Without
# --yes it only prints the plan (files, sizes, the commit message) and sends nothing. The token: env HF_SPACE_TOKEN,
# else the file ~/.hf/theta-fleet-token read into HF_SPACE_TOKEN here; it goes to curl on its standard input (a
# config, never argv), only to https://huggingface.co/api/spaces/kkhuong/theta-fleet, and is never printed. Run on the
# owner's Mac only: never in a pod or CI.
#
#   scripts/datagen/deploy_space.sh            # the plan
#   scripts/datagen/deploy_space.sh --yes      # deploy (only when the coordinator says so)
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
THETA=$(cd "$HERE/../.." && pwd)
readonly SPACE=kkhuong/theta-fleet
readonly ENDPOINT=https://huggingface.co
YES=0
case ${1:-} in --yes) YES=1 ;; "") ;; *) echo "usage: deploy_space.sh [--yes] (the target is always $SPACE)" >&2; exit 1 ;; esac
[ -z "${THETA_FLEET_SPACE:-}" ] || [ "$THETA_FLEET_SPACE" = "$SPACE" ] || { echo "refused: the target is always $SPACE" >&2; exit 1; }
[ -z "${HF_ENDPOINT:-}" ] || [ "$HF_ENDPOINT" = "$ENDPOINT" ] || { echo "refused: HF_ENDPOINT must be $ENDPOINT" >&2; exit 1; }
if [ -n "${RUNPOD_POD_ID:-}" ] || [ -n "${CI:-}" ] || [ -n "${GITHUB_ACTIONS:-}" ]; then echo "refused: deploy only from the owner's Mac" >&2; exit 1; fi

FILES=(README.md index.html app.js fleet.js style.css config.json)
TMP=$(mktemp -d "${TMPDIR:-/tmp}/theta-fleet-space.XXXXXX")
trap 'rm -rf "$TMP"' EXIT
for f in "${FILES[@]}"; do cp "$THETA/datagen/space/$f" "$TMP/$f"; done
cp "$THETA/datagen/mixes.json" "$TMP/mixes.json"
FILES+=(mixes.json)
# Never ship a token: refuse anything that looks like one.
if grep -lE 'hf_[A-Za-z0-9]{8,}' "$TMP"/* >/dev/null 2>&1; then echo "a token-like string in the Space files: refused" >&2; exit 1; fi

REV=$(git -C "$THETA" rev-parse --short HEAD 2>/dev/null || echo unknown)
MSG="fleet page from theta $REV"
NDJSON="$TMP/commit.ndjson"
printf '{"key":"header","value":{"summary":"%s","description":""}}\n' "$MSG" > "$NDJSON"
for f in "${FILES[@]}"; do
  printf '{"key":"file","value":{"path":"%s","encoding":"base64","content":"%s"}}\n' "$f" "$(base64 < "$TMP/$f" | tr -d '\n')" >> "$NDJSON"
done
echo "Space: $SPACE ($ENDPOINT)"
for f in "${FILES[@]}"; do printf '  %-12s %6d bytes\n' "$f" "$(wc -c < "$TMP/$f")"; done
echo "commit: $MSG"
if [ "$YES" != 1 ]; then echo "plan only (nothing sent); --yes deploys"; exit 0; fi

if [ -z "${HF_SPACE_TOKEN:-}" ] && [ -r "$HOME/.hf/theta-fleet-token" ]; then HF_SPACE_TOKEN=$(tr -d ' \n\r' < "$HOME/.hf/theta-fleet-token"); fi
[ -n "${HF_SPACE_TOKEN:-}" ] || { echo "no Space token (HF_SPACE_TOKEN or ~/.hf/theta-fleet-token)" >&2; exit 1; }
case $HF_SPACE_TOKEN in hf_*) ;; *) echo "the Space token does not start with hf_" >&2; exit 1 ;; esac
case $HF_SPACE_TOKEN in *[!A-Za-z0-9_-]*) echo "the Space token has unexpected characters" >&2; exit 1 ;; esac
code=$({
  printf 'url = "%s/api/spaces/%s/commit/main"\nrequest = "POST"\nsilent\nshow-error\nmax-time = 120\n' "$ENDPOINT" "$SPACE"
  printf 'header = "Authorization: Bearer %s"\n' "$HF_SPACE_TOKEN"
  printf 'header = "Content-Type: application/x-ndjson"\ndata-binary = "@%s"\noutput = "%s"\nwrite-out = "%%{http_code}"\n' "$NDJSON" "$TMP/out.json"
} | curl -q --config -) || { echo "deploy: curl failed" >&2; exit 1; }
unset HF_SPACE_TOKEN
if [ "$code" != 200 ]; then echo "deploy: HTTP $code: $(head -c 300 "$TMP/out.json")" >&2; exit 1; fi
echo "deployed: $ENDPOINT/spaces/$SPACE"
