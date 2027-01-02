#!/bin/bash
# The tests of a change to the app, its tests, docs and results only (public CI: ci/page-*, chosen by scripts/integrate.sh --ci-kind): all of
# theta-server, and every test of another crate that reads the docs or the app's folder,
# and the type checker over the app (scripts/check-app-types.sh). No solver tests: nothing they read has changed.
#
#   scripts/page-tests.sh [--self-test | --list]     (--list: the readers this runs, "crate file")
#
# --self-test (CI's lint job, on every branch): a Rust file outside theta-server that names a page, the app's folder or the folder of all
# crates as a path must be in READERS or, with the reason, in OTHERS; else a page would change and its test run nowhere before the landing.
# What it cannot see: a path put together from parts ("docs" joined to a variable's name).
# Plain bash 3.2 / grep.
set -u
cd "$(dirname "$0")/.." || exit 2

READERS="
theta-api tests/app_types.rs
theta-api tests/golden_ranges.rs
theta-api tests/operation_names.rs
theta-api tests/reference.rs
theta-api tests/research_methods.rs
theta-api tests/seeds.rs
theta-play tests/play.rs
theta-postflop src/decision_numbers.rs
theta-runtime src/environment.rs
theta-runtime src/number_text.rs
theta-runtime src/recordings.rs
theta-runtime tests/device_table.rs
"
# A page whose examples are compiled and run (rustdoc): the crate that takes it in.
EXAMPLES="
theta-study src/lib.rs
"
# Named there, not read: a refusal's text names the page; the updater asks whether a folder is Theta's checkout.
OTHERS="
theta-postflop src/method.rs
theta-update src/lib.rs
"

# "crate file" of every Rust file under CRATES that holds such a path in quotes, comments left out.
found() {
  (cd "$1" && grep -rnE '"(/?(\.\./)*)(docs(/[^ "]*)?|README\.md|(crates/)?theta-server/(web|tests|types)[^ "]*)"|join\("crates"\)' . --include='*.rs') |
    grep -vE '^[^:]+:[0-9]+: *//' | cut -d: -f1 | sed 's|^\./||' | grep -v '^theta-server/' | sort -u | sed 's|/| |'
}
unlisted() { found "$1" | while IFS= read -r f; do printf '%s' "$READERS$EXAMPLES$OTHERS" | grep -qxF "$f" || echo "$f"; done; }

case "${1:-}" in
  --list) printf '%s' "$READERS" | grep .; exit 0 ;;
  --self-test)
    T=$(mktemp -d "${TMPDIR:-/tmp}/page_tests.XXXXXX"); trap 'rm -rf "$T"' EXIT
    mkdir -p "$T/a/tests" "$T/b/src" "$T/theta-server/src"
    echo 'let a = root.join("../../docs/USAGE.md");' > "$T/a/tests/one.rs"
    echo 'let a = include_str!("../../../README.md");' > "$T/a/tests/two.rs"
    echo 'let a = root.join("../theta-server/web/app/js");' > "$T/a/tests/three.rs"
    printf '// root.join("docs/USAGE.md")\nlet a = "see docs/USAGE.md, there";\n' > "$T/b/src/lib.rs"
    echo 'let a = root.join("docs/USAGE.md");' > "$T/theta-server/src/lib.rs"
    got=$(unlisted "$T" | tr '\n' ',')
    [ "$got" = "a tests/one.rs,a tests/three.rs,a tests/two.rs," ] || { echo "self-test: found $got"; exit 1; }
    bad=0; now=$(found crates)
    while IFS= read -r f; do
      [ -z "$f" ] || { echo "crates/${f/ //} reads the docs or the app's folder and scripts/page-tests.sh does not run it: add it to READERS"; bad=1; }
    done <<< "$(unlisted crates)"
    while IFS= read -r f; do
      [ -z "$f" ] || printf '%s\n' "$now" | grep -qxF "$f" || { echo "crates/${f/ //} reads neither any more: take it off the list in scripts/page-tests.sh"; bad=1; }
    done <<< "$READERS$EXAMPLES$OTHERS"
    [ $bad = 0 ] && echo "page-tests: every reader of the docs and the app is on the list"
    exit $bad ;;
  "") ;;
  *) sed -n '2,/^set /p' "$0" | grep '^#'; exit 2 ;;
esac

# theta-cli is named each time so that every run, and CI's build of the programs before them, asks the shared crates for the same features: without
# it each run built all of Theta again (2026-12-31). None of its own tests is run.
# The readers in `src` are unit tests of that module, those in `tests` whole files.
rc=0
run() { cargo nextest run --profile fast-test --cargo-profile fast-test --locked --no-fail-fast -p theta-cli "$@" || rc=1; }
run -p theta-server -E 'package(theta-server)'
for crate in $(printf '%s' "$READERS" | grep . | cut -d' ' -f1 | sort -u); do
  args=(-p "$crate"); filter=
  while read -r c f; do
    [ "$c" = "$crate" ] || continue
    name=$(basename "$f" .rs)
    case $f in
      tests/*) args+=(--test "$name"); filter="$filter | binary(=$name)" ;;
      src/*) args+=(--lib); filter="$filter | (kind(lib) & test(/^${name}::/))" ;;
    esac
  done <<< "$READERS"
  run "${args[@]}" -E "${filter# | }"
done
for crate in $(printf '%s' "$EXAMPLES" | grep . | cut -d' ' -f1 | sort -u); do
  cargo test --profile fast-test --locked --doc -p theta-cli -p "$crate" || rc=1
done
bash scripts/check-app-types.sh || rc=1
exit $rc
