#!/bin/bash
# What a change needs tested on a Mac with a real graphics card, and nothing else (the owner, 2026-12-31: "just run what we need to run on the
# mac... no need to run full suite all the time"). The public CI tests everything that needs no card.
#
#   scripts/mac-tests.sh BASE HEAD         the groups the diff needs, one a line (none: nothing to run)
#   scripts/mac-tests.sh --run BASE HEAD   runs them
#   scripts/mac-tests.sh --all             every group and the whole suite (once a night, if main moved)
#   scripts/mac-tests.sh --self-test
#
# Groups: postflop, study, preflop, api: the tests of that crate that name the card, with the Metal kernels in. Exit 1 when one fails.
# Plain bash 3.2. The private repository's workflow theta-mac.yml runs this on the owner's Mac after a landing.
set -u
cd "$(dirname "$0")/.." || exit 2

# The groups whose tests can notice a change of PATH (relative to theta/). Only sources: a page, a document or a result needs no card.
groups_of() {
  case "$1" in
    Cargo.lock|rust-toolchain*|.cargo/*) echo postflop study preflop api ;;
    crates/*/tests/*gpu*|crates/theta-api/tests/*device*) c=${1#crates/theta-}; echo "${c%%/*}" ;;
    crates/theta-runtime/src/*|crates/theta-cards/src/*|crates/theta-payout/src/*) echo postflop study preflop api ;;
    crates/theta-postflop/src/*|crates/theta-postflop/Cargo.toml) echo postflop study api ;;
    crates/theta-preflop/src/*|crates/theta-preflop/Cargo.toml) echo preflop api ;;
    crates/theta-study/src/spots*|crates/theta-study/src/postflop.rs|crates/theta-study/Cargo.toml) echo study api ;;
    crates/theta-api/src/*|crates/theta-api/Cargo.toml) echo api ;;
  esac
}
# The groups of the paths on standard input, each once, in the order they run.
groups_of_paths() {
  local all=" " p g
  while IFS= read -r p; do for g in $(groups_of "${p#theta/}"); do all="$all$g "; done; done
  for g in postflop study preflop api; do case "$all" in *" $g "*) echo "$g" ;; esac; done
}
needed() { git diff --name-only --no-renames "$1" "$2" -- . | groups_of_paths; }

run_group() {
  # One test at a time: they share the card. THETA_GPU_TEST: without a card they fail instead of passing by.
  THETA_GPU_TEST=1 cargo test --profile fast-test --locked --no-fail-fast -p "theta-$1" --features gpu -- --test-threads 1 gpu metal device
}
run_all() {
  local failed= g
  for g in "$@"; do
    echo "== $g"
    if run_group "$g"; then echo "== $g: passed"; else failed="$failed $g"; fi
  done
  [ -z "$failed" ] || { echo "FAILED:$failed"; return 1; }
}

case "${1:-}" in
  --self-test)
    check() { got=$(printf '%s\n' $1 | groups_of_paths | tr '\n' ' '); [ "$got" = "$2" ] && echo "mac-tests $1: ok" || { echo "mac-tests $1: got '$got', want '$2'"; bad=1; }; }
    bad=0
    check "theta/crates/theta-server/web/app/js/play.js theta/docs/USAGE.md theta/results/x/README.md" ""
    check "theta/crates/theta-postflop/src/gpu.rs" "postflop study api "
    check "theta/crates/theta-preflop/src/betting.rs theta/crates/theta-server/web/app.css" "preflop api "
    check "theta/crates/theta-cards/src/pots.rs" "postflop study preflop api "
    check "theta/crates/theta-api/tests/preflop_mc_gpu.rs" "api "
    check "theta/crates/theta-history/src/writer.rs theta/crates/theta-play/src/rules.rs theta/crates/theta-pio/src/session.rs" ""
    exit $bad ;;
  --run) [ $# = 3 ] || exit 2; run_all $(needed "$2" "$3") ;;
  --all)
    rc=0; run_all postflop study preflop api || rc=1
    cargo test --profile fast-test --locked --no-fail-fast --workspace --exclude theta-check || rc=1
    exit $rc ;;
  -*|"") sed -n '2,12p' "$0" >&2; exit 2 ;;
  *) [ $# = 2 ] || exit 2; needed "$1" "$2" ;;
esac
