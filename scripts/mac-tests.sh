#!/bin/bash
# What a landing needs tested on a Mac with a real graphics card, and nothing else (the owner, 2026-12-31: "just run what we need to run on the
# mac... no need to run full suite all the time"). The public CI tests everything that needs no card.
#
#   scripts/mac-tests.sh BASE HEAD         the groups the diff needs, one a line (none: nothing to run)
#   scripts/mac-tests.sh --run BASE HEAD   runs them
#   scripts/mac-tests.sh --all             the whole suite, with the Metal kernels in
#   scripts/mac-tests.sh --install         from now on by itself on this Mac: looks at main every ten minutes, runs what a landing needs, and
#                                          everything once a night if main moved. --uninstall takes it away
#   scripts/mac-tests.sh --watch           one such look (what launchd starts)
#   scripts/mac-tests.sh --self-test
#
# Only what is on main ever runs here: no GitHub runner, which would run any branch's workflow. Its own clone and notes are in ~/.theta-mac; every
# result is a line of theta-mac.tsv on the branch theta-mac-results. Groups are crates: postflop, study, preflop, api. Exit 1 when one fails.
# Plain bash 3.2.
set -u
cd "$(dirname "$0")/.." || exit 2
HOME_DIR=$HOME/.theta-mac
AGENT=$HOME/Library/LaunchAgents/com.theta.mac-tests.plist

# The groups that can notice a change of PATH (relative to theta/): the crate and those above it. A page, a document or a result needs no card.
groups_of() {
  case "$1" in
    *.md) ;;
    Cargo.toml|Cargo.lock|rust-toolchain*|.cargo/*|crates/theta-runtime/*|crates/theta-cards/*|crates/theta-payout/*) echo postflop study preflop api ;;
    crates/theta-postflop/*) echo postflop study api ;;
    crates/theta-preflop/*) echo study preflop api ;;
    crates/theta-study/*) echo study api ;;
    crates/theta-api/*) echo api ;;
  esac
}
# The groups of the paths on standard input, each once, in the order they run.
groups_of_paths() {
  local all=" " p g
  while IFS= read -r p; do for g in $(groups_of "${p#theta/}"); do all="$all$g "; done; done
  for g in postflop study preflop api; do case "$all" in *" $g "*) echo "$g" ;; esac; done
}
# (No base to compare with, or one that is gone: everything, never nothing.)
needed() {
  local paths
  if paths=$(git -c core.quotePath=false diff --name-only --no-renames "$1" "$2" -- . 2>/dev/null); then echo "$paths" | groups_of_paths; else printf 'postflop\nstudy\npreflop\napi\n'; fi
}

# One test at a time: they share the card. THETA_GPU_TEST: without a card they fail instead of passing by.
card_test() { THETA_GPU_TEST=1 cargo test --profile fast-test --locked --no-fail-fast "$@"; }
# A group by day: the unit tests that name the card, and every test file whose text does.
run_group() {
  local rc=0 f tests=
  card_test -p "theta-$1" --features gpu --lib -- --test-threads 1 gpu metal device || rc=1
  for f in $(grep -liE 'gpu|metal|"device"' "crates/theta-$1"/tests/*.rs); do f=${f##*/}; tests="$tests --test ${f%.rs}"; done
  [ -z "$tests" ] || card_test -p "theta-$1" --features gpu $tests -- --test-threads 1 || rc=1
  return $rc
}
run_groups() {
  local failed= g
  for g in "$@"; do
    echo "== $g"
    if run_group "$g"; then echo "== $g: passed"; else failed="$failed $g"; fi
  done
  [ -z "$failed" ] || { echo "FAILED:$failed"; return 1; }
}
run_all() {
  local rc=0 g
  for g in postflop study preflop api; do card_test -p "theta-$g" --features gpu -- --test-threads 1 || rc=1; done
  cargo test --profile fast-test --locked --no-fail-fast --workspace --exclude theta-check --exclude theta-postflop --exclude theta-study \
    --exclude theta-preflop --exclude theta-api || rc=1
  return $rc
}

# A line of the results: "time, commit, what, passed or the tests that failed".
report() {
  local line old= parent= blob tree commit
  line=$(printf '%s\t%s\t%s\t%s' "$(date -u +%FT%TZ)" "$1" "$2" "$3")
  echo "$line" >> "$HOME_DIR/results.tsv"
  if git fetch -q origin theta-mac-results 2>/dev/null; then parent=$(git rev-parse FETCH_HEAD); old=$(git show "$parent:theta-mac.tsv") || return 1; old=$old$'\n'; fi
  blob=$(printf '%s%s\n' "$old" "$line" | git hash-object -w --stdin) || return 1
  tree=$(printf '100644 blob %s\ttheta-mac.tsv\n' "$blob" | git mktree) || return 1
  commit=$(git -c user.name="Theta's Mac tests" -c user.email=mac-tests@localhost commit-tree "$tree" ${parent:+-p "$parent"} -m "theta: Mac: $2 at $1: $3") || return 1
  # (An empty commit would delete the branch.)
  [ -n "$commit" ] && git push -q origin "$commit:refs/heads/theta-mac-results"
}

# What a log says of its run: the tests that failed, or that it did not build.
outcome() {
  local names; names=$(sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$1" | sort -u | head -20 | tr '\n' ' ')
  echo "FAILED: ${names:-it does not build, or a test program died (see the log on the Mac)}"
}

watch() {
  local head tree base what log=$HOME_DIR/last.log failed today
  export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" CARGO_INCREMENTAL=0 THETA_COMPAT=hrc THETA_TUNE=off
  export THETA_DATA_DIR=$HOME_DIR/data; mkdir -p "$THETA_DATA_DIR"
  cd "$HOME_DIR/repo/theta" || exit 2
  git fetch -q origin main || { echo "$(date -u +%FT%TZ) main could not be fetched" >&2; exit 0; } # (offline: the next look; watch.log says if it never can)
  head=$(git rev-parse FETCH_HEAD); tree=$(git rev-parse FETCH_HEAD:theta); base=$(cat "$HOME_DIR/tested" 2>/dev/null); today=$(date +%F)
  if [ "$head" != "$base" ]; then
    git checkout -q -f --detach "$head" || exit 1 # (-f: a test may have left a file changed)
    what=$(needed "${base:-none}" "$head" | tr '\n' ' ')
    if [ -n "$what" ]; then
      if run_groups $what > "$log" 2>&1; then failed=passed; else failed=$(outcome "$log"); fi
      report "${head:0:9}" "$what" "$failed"
      [ "$failed" = passed ] || cp "$log" "$HOME_DIR/failed-${head:0:9}.log"
    fi
    echo "$head" > "$HOME_DIR/tested" # (a failure is reported once; the night looks at everything again)
  # Everything: the first look after two in the morning (a Mac that slept: when it wakes), once a day at most, if main moved.
  elif [ "$(date +%H)" -ge 2 ] && [ "$(cat "$HOME_DIR/night-day" 2>/dev/null)" != "$today" ] && [ "$(cat "$HOME_DIR/night" 2>/dev/null)" != "$tree" ]; then
    echo "$tree" > "$HOME_DIR/night"; echo "$today" > "$HOME_DIR/night-day"
    if run_all > "$log" 2>&1; then failed=passed; else failed=$(outcome "$log"); fi
    report "${head:0:9}" "everything" "$failed"
    [ "$failed" = passed ] || cp "$log" "$HOME_DIR/failed-$today.log"
  fi
}

install() {
  [ "$(uname -s)" = Darwin ] || { echo "a Mac only" >&2; exit 2; }
  local origin; origin=$(git remote get-url origin) || exit 1
  mkdir -p "$HOME_DIR" "$(dirname "$AGENT")"
  [ -d "$HOME_DIR/repo/.git" ] || git clone -q --filter=blob:none --sparse "$origin" "$HOME_DIR/repo" || exit 1
  (cd "$HOME_DIR/repo" && git sparse-checkout set theta && git fetch -q origin main && git checkout -q --detach FETCH_HEAD) || exit 1
  [ -f "$HOME_DIR/tested" ] || git -C "$HOME_DIR/repo" rev-parse HEAD > "$HOME_DIR/tested"
  cat > "$AGENT" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>com.theta.mac-tests</string>
<key>ProgramArguments</key><array><string>/bin/bash</string><string>$HOME_DIR/repo/theta/scripts/mac-tests.sh</string><string>--watch</string></array>
<key>StartInterval</key><integer>600</integer>
<key>RunAtLoad</key><true/>
<key>Nice</key><integer>10</integer>
<key>StandardErrorPath</key><string>$HOME_DIR/watch.log</string>
</dict></plist>
P
  launchctl unload "$AGENT" 2>/dev/null; launchctl load "$AGENT" && echo "on: main is looked at every ten minutes; results: $HOME_DIR/results.tsv"
}

case "${1:-}" in
  --self-test)
    bad=0
    check() { got=$(printf '%s\n' $1 | groups_of_paths | tr '\n' ' '); [ "$got" = "$2" ] && echo "mac-tests $1: ok" || { echo "mac-tests $1: got '$got', want '$2'"; bad=1; }; }
    check "theta/crates/theta-server/web/app/js/play.js theta/docs/USAGE.md theta/results/x/README.md theta/crates/theta-api/README.md" ""
    check "theta/crates/theta-postflop/tests/pinned_answers.rs" "postflop study api "
    check "theta/crates/theta-preflop/src/betting.rs theta/crates/theta-server/web/app.css" "study preflop api "
    check "theta/crates/theta-runtime/Cargo.toml" "postflop study preflop api "
    check "theta/Cargo.toml" "postflop study preflop api "
    check "theta/crates/theta-study/src/best_size.rs" "study api "
    check "theta/crates/theta-history/src/writer.rs theta/crates/theta-play/src/rules.rs theta/crates/theta-server/tests/gpu_x.rs" ""
    [ "$(needed 0000000000000000000000000000000000000000 HEAD | wc -l | tr -d ' ')" = 4 ] && echo "mac-tests without a base: ok" || { echo "mac-tests without a base: not everything"; bad=1; }
    exit $bad ;;
  --run) [ $# = 3 ] || exit 2; run_groups $(needed "$2" "$3") ;;
  --all) run_all ;;
  --watch) watch ;;
  --install) install ;;
  --uninstall) launchctl unload "$AGENT" 2>/dev/null; rm -f "$AGENT"; echo "off (its folder $HOME_DIR stays)" ;;
  -*|"") sed -n '2,17p' "$0" >&2; exit 2 ;;
  *) [ $# = 2 ] || exit 2; needed "$1" "$2" ;;
esac
