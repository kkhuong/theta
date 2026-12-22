#!/bin/bash
# Fail when a change adds someone's home folder to a tracked file: /Users/<name>/, /home/<name>/ or the -Users-<name>-
# form of temporary folders. Public files use paths relative to the repository, or ~/... and $HOME for the rest.
#
#   scripts/path-scan.sh [BASE [HEAD]]     default origin/main HEAD; compares the two trees, so a fix on top is enough
#   scripts/path-scan.sh --self-test       the built-in cases
#
# Exit 0: nothing found. Exit 1: matches (file and count; the names are not printed). Exit 2: usage or git error.
# In the monorepo only theta/ is read. Allowed: the generic names of examples in NAMES, and the files in KEPT.
set -euo pipefail
NAMES="me you user name USER NAME x k runner ubuntu root"
# Files that keep a real path on purpose, theta-relative, each with its reason:
#   both: a VAULT model whose exact content is pinned by digests in crates/theta-api/tests/golden/formats.json
KEPT="crates/theta-api/tests/golden/files/model_v1.json results/models_2026-12-15/e5_vault_population.json"

scan() { # a diff on stdin
  LC_ALL=C awk -v names="$NAMES" -v kept="$KEPT" '
    BEGIN {
      n = split(names, a, " "); for (i = 1; i <= n; i++) ok[a[i]] = 1
      n = split(kept, a, " "); for (i = 1; i <= n; i++) skip[a[i]] = 1
      re = "(/Users/|(^|[^A-Za-z0-9_.~/-])/home/)[A-Za-z0-9_.-]+/|-Users-[A-Za-z0-9_.]+-"
    }
    /^diff --git / { header = 1; next }
    header && /^\+\+\+ / { f = substr($0, 5); sub(/\t$/, "", f); sub(/^b\//, "", f); sub(/^theta\//, "", f); next }
    /^@@ / { header = 0; next }
    !header && /^\+/ {
      if (f in skip) next
      s = substr($0, 2)
      while (match(s, re)) {
        m = substr(s, RSTART, RLENGTH); s = substr(s, RSTART + RLENGTH)
        sub(/^.*(\/Users\/|\/home\/|-Users-)/, "", m); sub(/[\/-]$/, "", m)
        if (!(m in ok)) { if (!(f in hits)) order[++files] = f; hits[f]++ }
      }
    }
    END { for (i = 1; i <= files; i++) print hits[order[i]] "\t" order[i]; exit files > 0 }
  '
}

if [ "${1:-}" = --self-test ]; then
  bad=0
  t() { # WANT(0|1) FILE LINE
    local got=0
    printf 'diff --git a/%s b/%s\n--- a/%s\n+++ b/%s\n@@ -0,0 +1 @@\n%s\n' "$2" "$2" "$2" "$2" "$3" | scan > /dev/null || got=1
    [ $got = "$1" ] || { echo "path-scan self-test: want $1, got $got: $3" >&2; bad=1; }
  }
  # The names are put together here so that this file does not match itself.
  u=/Users; h=/home; w=jdoe
  t 1 docs/a.md "+see $u/$w/Code/x"
  t 1 theta/docs/a.md "+\"$h/$w/x\""
  t 1 a.log "+/private/tmp/c/-Users-$w-Code/x"
  t 1 a.md "+$u/me/x and $u/$w/x"
  t 1 a.md "+++ $u/$w/x"
  t 0 a.md "-see $u/$w/Code/x"
  t 0 a.md " see $u/$w/Code/x"
  t 0 a.md "+$u/me/x $h/runner/x $u/<name>/x ~/Code/x \$HOME/x"
  t 0 a.md "+https://example.com$h/page/x shots$h/$w/x"
  t 0 results/models_2026-12-15/e5_vault_population.json "+$u/$w/x"
  [ $bad = 0 ] && echo "path-scan self-test: ok"
  exit $bad
fi
[ $# -le 2 ] || { sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }
base=${1:-origin/main}; head=${2:-HEAD}
top=$(git rev-parse --show-toplevel) || exit 2
git -C "$top" rev-parse -q --verify "$base^{commit}" > /dev/null || { echo "path-scan: no commit $base" >&2; exit 2; }
only=.; git -C "$top" cat-file -e "$head:theta" 2> /dev/null && only=theta
# diff.* settings of the user must not change the format.
git -C "$top" diff --text --no-color --no-ext-diff --src-prefix=a/ --dst-prefix=b/ -U0 "$base" "$head" -- "$only" | scan || {
  echo "path-scan: home folders with a user name in the added lines above (count, file): use a path relative to the" \
    "repository, ~/ or \$HOME (docs/agents.md section 9)" >&2
  exit 1
}
