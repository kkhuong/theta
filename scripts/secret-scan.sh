#!/bin/bash
# Scan the lines that commits add for live credentials before they are published (the public mirror,
# kkhuong/theta). Prints only the kind, the commit and the file of each match, never the matched text.
#
#   scripts/secret-scan.sh REV_RANGE     e.g. mirror-theta/main..SPLIT, or a single commit for its whole history
#
# Exit 0: nothing found. Exit 1: matches (listed). Exit 2: usage or git error.
# Kinds: Anthropic / OpenAI / GitHub / AWS / Slack / Google / Stripe keys, private key blocks, and quoted
# password / secret / api_key / token assignments of 8+ characters. Known public placeholders are allowed:
# PokerTracker 4's default local database password (theta-tracker's settings default).
set -euo pipefail
[ $# = 1 ] || { sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
ALLOW='"postgrespass"'
git log -p --no-color --no-ext-diff --format='@@COMMIT %h' "$1" | LC_ALL=C awk -v allow="$ALLOW" '
  BEGIN {
    n = 0
    k[++n] = "anthropic"; r[n] = "sk-ant-[A-Za-z0-9_-]{20,}"
    k[++n] = "openai";    r[n] = "sk-(proj-)?[A-Za-z0-9]{32,}"
    k[++n] = "github";    r[n] = "(ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}"
    k[++n] = "aws";       r[n] = "AKIA[0-9A-Z]{16}"
    k[++n] = "privkey";   r[n] = "-----BEGIN [A-Z ]*PRIVATE KEY-----"
    k[++n] = "slack";     r[n] = "xox[baprs]-[A-Za-z0-9-]{10,}"
    k[++n] = "google";    r[n] = "AIza[0-9A-Za-z_-]{35}"
    k[++n] = "stripe";    r[n] = "[sr]k_live_[A-Za-z0-9]{16,}"
    k[++n] = "password";  r[n] = "([Pp][Aa][Ss][Ss][Ww][Oo]?[Rr][Dd]|[Ss][Ee][Cc][Rr][Ee][Tt]|[Aa][Pp][Ii]_?[Kk][Ee][Yy]|[Tt][Oo][Kk][Ee][Nn])[ \t]*[:=][ \t]*[\"\x27][^\"\x27 \t]{8,}[\"\x27]"
    found = 0
  }
  /^@@COMMIT / { c = $2; next }
  /^\+\+\+ /   { f = substr($0, 5); sub(/^b\//, "", f); next }
  /^\+/ {
    if (index($0, allow)) next
    for (i = 1; i <= n; i++) if ($0 ~ r[i]) { key = k[i] " " c " " f; if (!(key in seen)) { seen[key] = 1; print k[i] "\t" c "\t" f; found = 1 } }
  }
  END { exit found }
' || { echo "secret-scan: possible credentials in $1 (kind, commit, file above); nothing was published" >&2; exit 1; }
