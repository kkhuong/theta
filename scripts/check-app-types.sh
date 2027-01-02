#!/bin/bash
# The app's code (crates/theta-server/web/app/js) under TypeScript's checker: a name that does not exist, an argument no operation takes, a field no answer
# has, a value that may be missing. Nothing is compiled or served: the types are in JSDoc comments and in crates/theta-server/types.
#
#   scripts/check-app-types.sh [FILE.js... | --lower | --self-test]     (FILE.js: every fault of these, on the list or not; --lower: take clean files off the list)
#
# The files on types/unchecked.txt are not held to it yet, only to EVERYWHERE; the list may only get shorter: a file on it without a fault must leave
# (--lower), a new file starts without one (the parts of a listed file that is cut take its place). In a checked file `any` needs its reason on the same line, "(any: why)", and @ts-expect-error too; @ts-ignore and
# @ts-nocheck are refused.
#
# The checker is TypeScript, its version pinned in types/package-lock.json, installed there once (npm ci). Building and using Theta needs neither it nor node.
# Without node, or without the network the first time, this says "skipped" and passes; on a CI machine (CI is set) it fails. Exit 1 with one line per fault.
set -u
cd "$(dirname "$0")/.." || exit 2
TYPES=$PWD/crates/theta-server/types
# A name or a module that is not there stops a page in any file.
EVERYWHERE='TS(2304|2305|2307|2552|2614|2724)'

skip() { echo "app types: skipped: $1"; [ -z "${CI:-}" ]; exit; }

# The faults under the folder of a tsconfig.json: "FILE.js(line,column): error TS…: …", FILE as below app/js ("postflop/side.js").
faults() {
  node "$TYPES/node_modules/typescript/bin/tsc" -p "$1" --pretty false |
    sed -nE -e '/^[^(]+\([0-9]+,[0-9]+\): error /!d' -e 's#^[^(]*/app/js/##' -e 't named' -e 's#^[^(]*/##' -e ':named' -e p
}

# What the checker cannot be told to refuse: words that switch it off without a reason, in FILE...
silenced() {
  awk '{ f = FILENAME; if (!sub(/.*\/app\/js\//, "", f)) sub(/.*\//, "", f) }
    /@ts-(ignore|nocheck)/ { print f "(" FNR ",1): error: @ts-expect-error with its reason, never @ts-ignore or @ts-nocheck" }
    /@ts-expect-error *(\*\/)? *$/ { print f "(" FNR ",1): error: @ts-expect-error without its reason" }
    /@(type|param|returns|typedef|property|template)[^{]*\{(.*[^a-zA-Z_.])?any[^a-zA-Z_:]/ && !/\(any: / { print f "(" FNR ",1): error: `any` without its reason, \"(any: why)\"" }' "$@" /dev/null
}

# FAULTS FILE.js: the lines of that file.
of() { awk -v f="$2(" 'index($0, f) == 1' "$1"; }

# FAULTS LIST: the lines that count: every fault of a file that is not on the list, those of EVERYWHERE in the others, and a listed file without any.
judge() {
  awk -v everywhere="error $EVERYWHERE:" '
    { sub(/\r$/, "") }
    NR == FNR { if ($0 != "" && $0 !~ /^#/) listed[$0] = 1; next }
    { f = $0; sub(/\(.*/, "", f); bad[f] = 1; if (!(f in listed) || $0 ~ everywhere) print }
    END { for (f in listed) if (!(f in bad)) print f ": no fault left, take it off crates/theta-server/types/unchecked.txt (scripts/check-app-types.sh --lower)" }' "$2" "$1"
}

command -v node >/dev/null && command -v npm >/dev/null || skip "node is not installed"
if ! cmp -s "$TYPES/package-lock.json" "$TYPES/node_modules/.of-lock"; then
  (cd "$TYPES" && npm ci --no-audit --no-fund --silent) >/dev/null 2>&1 || skip "TypeScript could not be installed (npm ci in crates/theta-server/types)"
  cp "$TYPES/package-lock.json" "$TYPES/node_modules/.of-lock"
fi
T=$(mktemp -d "${TMPDIR:-/tmp}/app_types.XXXXXX"); trap 'rm -rf "$T"' EXIT
LIST=$TYPES/unchecked.txt
JS=crates/theta-server/web/app/js

if [ "${1:-}" = --self-test ]; then
  sed 's#"include".*#"include": ["*.js", "app/js/page/*.js", "*.d.ts"]#' "$TYPES/tsconfig.json" > "$T/tsconfig.json"
  cp "$TYPES"/*.d.ts "$T"
  echo '/** @param {number} x */ export const twice = (x) => x * 2;' > "$T/clean.js"
  echo 'import { twice } from "./clean.js"; export const y = twice("2");' > "$T/wrong.js"
  echo 'export const f = (x) => x;' > "$T/old.js"
  echo 'export const f = (x) => x + nowhere;' > "$T/worse.js"
  printf '%s\n' '/** @type {import("./operations").Arguments["postflop_node"]} */' 'export const a = { handel: "x" };' > "$T/args.js"
  printf '%s\n' '// @ts-ignore' '/** @param {any} x */' '/** @param {any} x (any: a file of any kind) */' 'export const g = (x) => x;' > "$T/quiet.js"
  mkdir -p "$T/app/js/page"; cp "$T/old.js" "$T/app/js/page/old.js"; cp "$T/old.js" "$T/app/js/page/part.js"
  printf '%s\n' '# a comment' page/old.js old.js worse.js clean.js > "$T/list"
  { faults "$T"; silenced "$T"/*.js "$T"/app/js/page/*.js; } > "$T/found"
  got=$(judge "$T/found" "$T/list" | sed -E 's/^([a-z/]+)\.js(\(([0-9]+),[0-9]+\): error( TS[0-9]+)?)?.*/\1\3\4/' | sort | tr '\n' ',')
  want='args2 TS2561,clean,page/part1 TS7006,quiet1,quiet2,worse1 TS2304,wrong1 TS2345,'
  [ "$got" = "$want" ] && echo "app types: the check finds what it should: ok" || { echo "app types: self-test: got $got, wanted $want"; exit 1; }
  exit 0
fi

{ faults "$TYPES"; silenced $(find "$JS" -name '*.js' | grep -vxF "$(sed "s#^#$JS/#" "$LIST")"); } > "$T/found"
case "${1:-}" in
  --lower)
    { grep '^#' "$LIST"; grep -v '^#' "$LIST" | while IFS= read -r f; do [ -n "$(of "$T/found" "$f")" ] && echo "$f"; done; } > "$T/list"
    cp "$T/list" "$LIST" ;;
  *.js)
    for f in "$@"; do of "$T/found" "${f##*app/js/}"; done | sort -u; exit 0 ;;
  "") ;;
  *) sed -n '2,/^set /p' "$0" | grep '^#'; exit 2 ;;
esac
judge "$T/found" "$LIST" | sort > "$T/bad"
cat "$T/bad"
all=$(find "$JS" -name '*.js' | grep -c .); left=$(grep -vc '^#' "$LIST")
[ -s "$T/bad" ] || echo "app types: $((all - left)) of $all files checked, $left still on the list"
[ ! -s "$T/bad" ]
