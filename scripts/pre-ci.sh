#!/bin/bash
# Every cheap check the public CI runs, locally, before anything is pushed (a CI round costs 30-90 minutes; each check
# here costs seconds). Run it before any CI push or merge request; scripts/ci-branch.sh and scripts/integrate.sh run it
# themselves and refuse to push when it fails.
#
#   scripts/pre-ci.sh [--ref REF] [--base BASE] [--no-ops] [--no-clippy] [--bin THETA_BINARY]
#
#   --ref REF    the commit to check (default HEAD; another commit is checked out in a temporary detached worktree, removed on exit)
#   --base BASE  what the push adds to (default origin/main)
#   --no-ops     skip the docs/operations.md freshness check
#   --no-clippy  skip the clippy check (it builds the changed crates)
#   --bin FILE   the theta binary for that check (default: $THETA_BIN, else $CARGO_TARGET_DIR/{fast-test,release}/theta
#                or target/{fast-test,release}/theta; skipped with a notice when none exists)
#
# Checks (independent ones run in parallel; ~40 s on a clean tree, check-arch is the long one):
#   arch     scripts/check-arch.sh --strict: layers, file-size limit (3,000 lines), programs.toml names and the
#            unsafe-site registry gate (safety/unsafe_sites.toml, scripts/check_unsafe.py; group 8)
#   paths    scripts/path-scan.sh BASE REF (+ its --self-test, a CI lint step): no /Users/<name>/ in what is added
#   secrets  scripts/secret-scan.sh over BASE..REF (the commits being pushed)
#   syntax   bash -n on the changed shell scripts (ci-branch.sh / integrate.sh run them in the lint job)
#   ops      docs/operations.md equals `theta ops --markdown` (check-docs / the golden tests read it); needs a binary
#            built from REF, so a stale binary can fail it: rebuild first
#   fmt      WARN only (FMT_BLOCKING=0): rustfmt --check on the changed .rs files; becomes blocking with the
#            theta-warnings-zero cleanup (CI's `cargo fmt --all --check` is continue-on-error until then too)
#   clippy   cargo clippy -p <changed crates> --all-targets through gate.sh; fails on any warning or error on a line
#            this change adds (default features; gpu features: add them by hand). Needs a build: --no-clippy skips it
#   goldens  WARN only: golden / expected files a changed source likely affects and this change did not touch
# Not here (they need the full build or tests): the suite, doctests, clippy on unchanged crates, check-docs against a fresh binary.
#
# Exit 0: no FAIL. Exit 1: a FAIL (listed at the end). Exit 2: usage.
# Emergency override: PRE_CI_SKIP="reason" makes failures non-blocking (exit 0) and appends the reason, the commit and
# the failing checks to ${PRE_CI_LOG:-$HOME/.theta-pre-ci-overrides.log}.
set -uo pipefail
THETA=$(cd "$(dirname "$0")/.." && pwd)
CODE=$(git -C "$THETA" rev-parse --show-toplevel)
ref=HEAD; base=; ops=1; clippy=1; bin=${THETA_BIN:-}
while [ $# -gt 0 ]; do
  case $1 in
    --ref) ref=$2; shift ;;
    --base) base=$2; shift ;;
    --no-ops) ops=0 ;;
    --no-clippy) clippy=0 ;;
    --bin) bin=$2; shift ;;
    *) sed -n '2,/^set /p' "$0" | grep '^#'; exit 2 ;;
  esac
  shift
done
sha=$(git -C "$CODE" rev-parse --verify -q "$ref^{commit}") || { echo "pre-ci: no such ref $ref" >&2; exit 2; }
if [ -z "$base" ]; then
  base=origin/main   # monorepo history; the mirror holds a split history with no common commits
fi
# The monorepo has theta/ plus other projects; the mirror's history is theta/ only, so the range is what BASE lacks.
git -C "$CODE" rev-parse -q --verify "$base" >/dev/null || { echo "pre-ci: no base $base (git fetch origin)" >&2; exit 2; }
FMT_BLOCKING=0   # theta-warnings-zero: 1 (rustfmt failures then block, as clippy on added lines does)
T0=$SECONDS
W=$(mktemp -d "${TMPDIR:-/tmp}/theta-pre-ci.XXXXXX"); trap 'cleanup' EXIT
cleanup() { [ -z "${WT:-}" ] || git -C "$CODE" worktree remove --force "$WT" >/dev/null 2>&1; rm -rf "$W"; git -C "$CODE" worktree prune >/dev/null 2>&1; }

# The tree the file-based checks read: the working tree when REF is HEAD, else REF checked out in a temporary worktree.
tree=$THETA
if [ "$sha" != "$(git -C "$CODE" rev-parse HEAD)" ]; then
  # a detached worktree, not `git archive`: check-arch (programs.toml names) needs a real repository
  WT=$W/wt; git -C "$CODE" worktree add -q --detach "$WT" "$sha" >/dev/null 2>&1 || { echo "pre-ci: cannot check out $sha" >&2; exit 2; }
  tree=$WT/theta
fi
# A dirty working tree is what arch reads when REF is HEAD; say so, since CI reads the commit.
dirty=
[ "$tree" != "$THETA" ] || [ -z "$(git -C "$CODE" status --porcelain --untracked-files=no -- theta)" ] || dirty=1

changed=$(git -C "$CODE" diff --name-only --diff-filter=ACMR "$base...$sha" -- theta | sed 's#^theta/##')
echo "pre-ci: $(git -C "$CODE" rev-parse --short "$sha") against $base; $(printf '%s\n' "$changed" | grep -c .) changed files${dirty:+; WARNING: uncommitted changes in theta/ (arch reads them, CI will not)}"

run() { # NAME CMD...: output to $W/NAME.out, exit code to $W/NAME.rc
  local n=$1; shift; ( "$@" >"$W/$n.out" 2>&1; echo $? >"$W/$n.rc" ) &
}
c_arch()    { cd "$tree" && bash scripts/check-arch.sh --strict; }
c_paths()   { cd "$CODE" && bash "$THETA/scripts/path-scan.sh" --self-test >/dev/null && bash "$THETA/scripts/path-scan.sh" "$base" "$sha"; }
c_secrets() { bash "$THETA/scripts/secret-scan.sh" "$base..$sha"; }
c_syntax()  {
  local f rc=0
  for f in $(printf '%s\n' "$changed" | grep '\.sh$'); do
    [ -f "$tree/$f" ] || continue
    bash -n "$tree/$f" || { echo "syntax error: $f"; rc=1; }
  done; return $rc
}
c_ops() {
  [ "$ops" = 1 ] || { echo "SKIP (--no-ops)"; return 99; }
  local b=$bin t
  if [ -z "$b" ]; then
    for t in "${CARGO_TARGET_DIR:-}" "$THETA/target"; do
      [ -n "$t" ] || continue
      for p in fast-test release; do [ -x "$t/$p/theta" ] && { b=$t/$p/theta; break 2; }; done
    done
  fi
  [ -n "$b" ] && [ -x "$b" ] || { echo "SKIP no theta binary (--bin FILE or build one)"; return 99; }
  "$b" ops --markdown 2>&1 | cmp -s - "$tree/docs/operations.md" \
    || { echo "docs/operations.md differs from \`$b ops --markdown\` (regenerate: $b ops --markdown > docs/operations.md; if the binary is older than REF, rebuild it first)"; return 1; }
  echo "ok ($b)"
}
c_fmt() { # every changed .rs file should be rustfmt-clean. WARN only until theta-warnings-zero lands (formatting whole files now
  # would conflict with pending batches); that branch sets FMT_BLOCKING=1 below.
  local f files=() bad
  for f in $(printf '%s\n' "$changed" | grep '\.rs$'); do [ -f "$tree/$f" ] && files+=("$tree/$f"); done
  [ ${#files[@]} -gt 0 ] || { echo "no changed .rs files"; return 0; }
  rustfmt --version >/dev/null 2>&1 || { echo "SKIP no rustfmt"; return 99; }
  # rustfmt also walks `mod` children: keep only the changed files
  bad=$(rustfmt --check --color never --edition 2021 "${files[@]}" 2>/dev/null | sed -n 's/^Diff in \(.*\):[0-9]*:$/\1/p' | sort -u \
        | while read -r f; do printf '%s\n' "$changed" | grep -qxF "${f#$tree/}" && echo "${f#$tree/}"; done)
  [ -z "$bad" ] || { printf '%s\n' "$bad" | sed 's/^/not rustfmt-clean (cargo fmt -p CRATE, or rustfmt --edition 2021 FILE): /'; return ${FMT_BLOCKING:-0}; }
  echo "no changed file needs formatting"
}
# clippy on the crates a change touches, blocking for what the change adds: compiler and clippy warnings whose line is
# an added line of a changed file (older warnings elsewhere are the cleanup branch's job). Builds through gate.sh (the
# Mac's build slots; GATE_SLOTS from the environment), CARGO_TARGET_DIR from the environment (default theta/target).
# Reads the working tree, so it only runs for REF = HEAD.
c_clippy() {
  [ "$clippy" = 1 ] || { echo "SKIP (--no-clippy)"; return 99; }
  [ "$tree" = "$THETA" ] || { echo "SKIP (REF is not HEAD: clippy reads the working tree)"; return 99; }
  local crates c gate=${GATE_SH:-$HOME/Code/handoff/theta-2026-12-21/scripts/gate.sh} args=() out
  crates=$(printf '%s\n' "$changed" | sed -n 's#^crates/\([^/]*\)/.*\.rs$#\1#p' | sort -u)
  # Crates outside the workspace (Cargo.toml's exclude: theta-desktop, theta-tracker) are not `-p` targets.
  local excluded; excluded=$(sed -n 's/^exclude *= *\[\(.*\)\]/\1/p' "$tree/Cargo.toml" | tr ',' '\n' | sed -n 's#.*"crates/\([^"]*\)".*#\1#p')
  [ -z "$excluded" ] || crates=$(printf '%s\n' "$crates" | grep -vxF "$excluded" || true)
  [ -n "$crates" ] || { echo "no changed Rust crates"; return 0; }
  for c in $crates; do args+=(-p "$c"); done
  [ -x "$gate" ] || gate=
  out=$(cd "$THETA" && ${gate:+bash "$gate"} cargo clippy --locked "${args[@]}" --all-targets --message-format=short 2>&1) \
    || { printf '%s\n' "$out" | grep -E '^(error|warning)|: error' | head -20; echo "cargo clippy failed to build"; return 1; }
  # added lines per file: "FILE LINE" pairs from the zero-context diff
  git -C "$CODE" diff -U0 "$base...$sha" -- theta | awk '
    /^\+\+\+ b\// { f = substr($0, 7); sub(/^theta\//, "", f); next }
    /^@@ / { split($3, a, ","); s = substr(a[1], 2) + 0; n = (a[2] == "" ? 1 : a[2] + 0); for (i = 0; i < n; i++) print f, s + i }' | sort -u >"$W/added.txt"
  # BSD sed has no \| : parse with awk (paths are relative, or absolute under $THETA)
  printf '%s\n' "$out" | awk -v root="$THETA/" '
    NR == FNR { add[$1 " " $2] = 1; next }
    { line = $0; sub("^" root, "", line)
      if (match(line, /^crates\/[^:]+:[0-9]+:[0-9]+: (warning|error)/)) {
        split(line, p, ":"); if ((p[1] " " p[2]) in add) print line } }' "$W/added.txt" - | sort -u >"$W/clippy.txt"
  [ ! -s "$W/clippy.txt" ] || { sed 's/^/clippy: /' "$W/clippy.txt" | head -30; return 1; }
  echo "ok ($(printf '%s\n' "$crates" | wc -l | tr -d ' ') crates)"
}
c_goldens() {
  local f d seen=
  warn() { # CHANGED-SOURCE-GLOB GOLDEN-DIR NOTE
    printf '%s\n' "$changed" | grep -q "$1" || return 0
    printf '%s\n' "$changed" | grep -q "^$2" && return 0
    echo "${1#^} changed, $2 not touched: $3"
  }
  warn '^crates/theta-api/src' crates/theta-api/tests/golden 'API goldens (cases/expected, formats.json) may need GOLDEN_UPDATE=1'
  warn '^crates/theta-api/src' crates/theta-cli/tests/golden 'CLI goldens ops_json / help_* may need GOLDEN_UPDATE=1'
  warn '^crates/theta-api/src' docs/operations.md 'regenerate with theta ops --markdown'
  warn '^crates/theta-cli/src' crates/theta-cli/tests/golden 'help_* / call_* goldens may be affected'
  warn '^crates/theta-\(pio\|postflop\)/src' crates/theta-pio/tests/golden 'Pio goldens (THETA_GOLDEN_RECORD=1) may be affected'
  warn '^crates/theta-\(preflop\|icm\|core\)/src' crates/theta-api/tests/golden 'solver-output goldens may be affected'
  warn '^crates/theta-save/src' crates/theta-api/tests/golden/files 'saved-format goldens (formats.json digests) may be affected'
  warn '^programs.toml' crates/theta-cli/tests/golden 'program names appear in help_* goldens'
  return 0
}
run arch c_arch; run paths c_paths; run secrets c_secrets; run syntax c_syntax; run ops c_ops; run fmt c_fmt; run clippy c_clippy; run goldens c_goldens
wait

fails=()
for n in arch paths secrets syntax ops fmt clippy goldens; do
  rc=$(cat "$W/$n.rc" 2>/dev/null || echo 1); out=$(sed 's/^/      /' "$W/$n.out")
  case $n in
    goldens|fmt)
      if [ -n "$(grep -v '^ *\(no changed\|SKIP\)' <<<"$out" | grep -v '^ *$')" ] && ! grep -q 'no changed' <<<"$out"; then echo "WARN  $n"; printf '%s\n' "$out" | head -20; else echo "ok    $n"; fi ;;
    *)
      case $rc in
        0) echo "ok    $n" ;;
        99) echo "skip  $n: $(head -1 "$W/$n.out")" ;;
        *) echo "FAIL  $n"
           if [ $n = arch ]; then printf '%s\n' "$out" | grep -E '\[ \]|arch violations'
           else printf '%s\n' "$out" | grep -v '^ *$' | tail -25; fi
           fails+=("$n") ;;
      esac ;;
  esac
done
echo "pre-ci: $((SECONDS - T0)) s"
if [ ${#fails[@]} -gt 0 ]; then
  echo "pre-ci: FAILED: ${fails[*]}"
  if [ -n "${PRE_CI_SKIP:-}" ]; then
    lg=${PRE_CI_LOG:-$HOME/.theta-pre-ci-overrides.log}
    echo "$(date '+%F %T') $(git -C "$CODE" rev-parse --short "$sha") failed: ${fails[*]} override: $PRE_CI_SKIP" >>"$lg"
    echo "pre-ci: OVERRIDDEN (PRE_CI_SKIP, logged in $lg)"; exit 0
  fi
  echo "pre-ci: fix these before pushing (emergency only: PRE_CI_SKIP='reason')"; exit 1
fi
echo "pre-ci: ok"
