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
# Gigabytes: a build folder with every test program in it (31 of them measured on Linux without the GPU features: some 340 programs of 90 MB, most
# of it the preflop data), and the least a run is given on top of what is built (new packages or features build all of it beside the old).
WHOLE_GB=40 LEAST_GB=12
export CARGO_PROFILE_FAST_TEST_STRIP=symbols # (a tenth smaller, and nobody reads their symbols)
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

# A line of the results: "time, commit, what, passed or what outcome says". Exit 1: it is not on the branch.
report() {
  local line old= parent= blob tree commit
  line=$(printf '%s\t%s\t%s\t%s' "$(date -u +%FT%TZ)" "$1" "$2" "$3")
  if git fetch -q origin theta-mac-results 2>/dev/null; then parent=$(git rev-parse FETCH_HEAD); old=$(git show "$parent:theta-mac.tsv") || return 1; old=$old$'\n'; fi
  blob=$(printf '%s%s\n' "$old" "$line" | git hash-object -w --stdin) || return 1
  tree=$(printf '100644 blob %s\ttheta-mac.tsv\n' "$blob" | git mktree) || return 1
  commit=$(git -c user.name="Theta's Mac tests" -c user.email=mac-tests@localhost commit-tree "$tree" ${parent:+-p "$parent"} -m "theta: Mac: $2 at $1: $3") || return 1
  # (An empty commit would delete the branch.)
  [ -n "$commit" ] && git push -q origin "$commit:refs/heads/theta-mac-results" || return 1
  echo "$line" >> "$HOME_DIR/results.tsv"
}

# What a log says of its run: "FAILED: the tests", or "NOT RUN: why", where it did not build, a test program died or the disk was full. The reason
# is public: the first error, without paths.
outcome() {
  local names why=
  # (Of the list at a program's end too: what a test writes can stand between its name and its FAILED.)
  names=$({ sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$1"
    awk '/^failures:$/ { n = 0 } /^    [^ ]/ { name[++n] = substr($0, 5) } /^test result: FAILED/ { for (i = 1; i <= n; i++) print name[i]; n = 0 }' "$1"
  } | sort -u | head -20 | tr '\n' ' ')
  # (A full disk has no room for the log's own word of it either.)
  if disk_full || grep -q 'No space left on device' "$1"; then why="the disk is full"
  elif [ -z "$names" ] || grep -q '^error: could not compile' "$1"; then
    # (Of a program that does not build before the word that a test failed.)
    why=$(grep -E '^(error|fatal)|\(signal: ' "$1" | grep -v -m 1 '^error: test failed' || grep -m 1 '^error' "$1" || echo "no error in the log")
  fi
  echo "${why:+NOT RUN: $(echo "$why" | without_paths)${names:+; }}${names:+FAILED: $names}"
}
# (The home folder first: its name may hold a space. Of a program that was built its own name stays.)
without_paths() {
  awk -v home="$HOME" '{ while (home != "" && (i = index($0, home)) > 0) $0 = substr($0, 1, i - 1) "~" substr($0, i + length(home)); print }' \
    | tr -d '\033' | tr '\t' ' ' | sed -E -e "s#[^][ \`'\"(),]*/target/([^][ \`'\"(),]*/)?([^][/ \`'\"(),]+)#\2#g" -e "s#[^][ \`'\"(),]*[/\\\\][^][ \`'\"(),]*#(path)#g" | cut -c1-200
}

# What is remembered between looks: whole or not at all, so that a full disk never leaves an empty note, which reads as "never". Exit 1: not kept.
keep() { # NAME TEXT
  { echo "$2" > "$HOME_DIR/$1.new"; } 2>/dev/null && [ "$(cat "$HOME_DIR/$1.new")" = "$2" ] && mv -f "$HOME_DIR/$1.new" "$HOME_DIR/$1"
}
kept() { cat "$HOME_DIR/$1" 2>/dev/null; }

free_gb() { df -Pk "$HOME_DIR" | awk 'NR == 2 { print int($4 / 1048576) }'; }
disk_full() { [ "$(free_gb)" -lt 1 ]; }
built_gb() { du -sk "$HOME_DIR/repo/theta/target" 2>/dev/null | awk '{ print int($1 / 1048576) }'; }
# Before a run: with less free than it may need, this script's own build folder goes, and nothing else.
make_room() {
  local target=$HOME_DIR/repo/theta/target p need
  [ -d "$target" ] || return 0
  need=$((WHOLE_GB - $(built_gb))); [ $need -ge $LEAST_GB ] || need=$LEAST_GB
  [ "$(free_gb)" -lt $need ] || return 0
  # (A link on the way would lead elsewhere.)
  for p in "$HOME_DIR" "$HOME_DIR/repo" "$HOME_DIR/repo/theta" "$target"; do [ -d "$p" ] && [ ! -L "$p" ] || return 0; done
  rm -rf "$target"
}

# WHAT of main at $head, by the command after it, until a line of it is reported; exit 1: not yet, the next look goes on. One note says how far it
# is: "$head WHAT", then the tries begun and what is to be reported ("told": it was). A try is noted before it starts, and what cannot be noted does not
# start: whatever a run leaves behind, or whoever stops it, there are two at most.
tested() {
  local what=$1 log=$HOME_DIR/last.log of= tries=0 said=; shift
  make_room
  { read -r of; read -r tries said; } 2>/dev/null < "$HOME_DIR/run"
  [ "$of" = "$head $what" ] || { tries=0; said=; }
  [ "$said" != told ] || return 0
  if [ -z "$said" ] && [ "$tries" -ge 2 ]; then said="NOT RUN: tried twice, the last time stopped before its end"
  elif [ -z "$said" ]; then
    tries=$((tries + 1))
    keep run "$head $what"$'\n'"$tries" || { echo "no room for a note in $HOME_DIR: nothing was run" >&2; return 1; }
    if "$@" > "$log" 2>&1; then said=passed; else said=$(outcome "$log"); cp "$log" "$HOME_DIR/failed-${head:0:9}.log"; fi
    ! disk_full || make_room # (the result needs some too)
    case "$tries $said" in "1 NOT RUN"*) report "${head:0:9}" "$what" "$said"; return 1 ;; esac
  fi
  keep run "$head $what"$'\n'"$tries $said"
  report "${head:0:9}" "$what" "$said" || return 1
  keep run "$head $what"$'\n'"$tries told"
}

# One look at main, at HEAD, whose theta/ is TREE.
look() {
  local head=$1 tree=$2 base what today last= all=
  base=$(kept tested); today=$(date +%F)
  { read -r last all; } 2>/dev/null < "$HOME_DIR/night"
  if [ "$head" != "$base" ]; then
    git checkout -q -f --detach "$head" || return 1 # (-f: a test may have left a file changed)
    what=$(needed "${base:-none}" "$head" | tr '\n' ' ')
    [ -z "$what" ] || tested "${what% }" run_groups $what || return 0
    keep tested "$head" # (a failure is reported once; the night looks at everything again)
  # Everything: the first look after two in the morning (a Mac that slept: when it wakes), if main moved since the last such run. A night without
  # news is over too, or the next landing's look would start it by day. (`night`: the day of the last one, and the tree everything was last run on.)
  elif [ "$(date +%H)" -ge 2 ] && [ "$last" != "$today" ]; then
    [ "$all" = "$tree" ] || tested everything run_all || return 0
    keep night "$today $tree"
  fi
}

watch() {
  export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" CARGO_INCREMENTAL=0 THETA_COMPAT=hrc THETA_TUNE=off
  export THETA_DATA_DIR=$HOME_DIR/data; mkdir -p "$THETA_DATA_DIR"
  unset CARGO_TARGET_DIR # (make_room empties the clone's own)
  cd "$HOME_DIR/repo/theta" || exit 2
  ! disk_full || make_room # (git writes before a run does)
  git fetch -q origin main || { echo "$(date -u +%FT%TZ) main could not be fetched" >&2; exit 0; } # (offline: the next look; watch.log says if it never can)
  look "$(git rev-parse FETCH_HEAD)" "$(git rev-parse FETCH_HEAD:theta)"
}

install() {
  [ "$(uname -s)" = Darwin ] || { echo "a Mac only" >&2; exit 2; }
  local origin; origin=$(git remote get-url origin) || exit 1
  mkdir -p "$HOME_DIR" "$(dirname "$AGENT")"
  [ -d "$HOME_DIR/repo/.git" ] || git clone -q --filter=blob:none --sparse "$origin" "$HOME_DIR/repo" || exit 1
  (cd "$HOME_DIR/repo" && git sparse-checkout set theta && git fetch -q origin main && git checkout -q --detach FETCH_HEAD) || exit 1
  [ -s "$HOME_DIR/tested" ] || keep tested "$(git -C "$HOME_DIR/repo" rev-parse HEAD)" || exit 1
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

# The looks of some days, in a folder of their own, with every command that is not this script's a fake: what ran, what was reported.
self_test_looks() (
  W=$(mktemp -d "${TMPDIR:-/tmp}/theta-mac-test.XXXXXX") || exit 1
  trap 'rm -rf "$W"' EXIT
  HOME="$W/Some One"; HOME_DIR=$HOME/.theta-mac; bad=0
  mkdir -p "$HOME_DIR/repo/theta/target/fast-test" "$HOME_DIR/repo/theta/src" "$W/elsewhere"
  echo 2027-01-05 > "$HOME_DIR/night"; day=2027-01-05 hour=12 gb=15 built=33 online=1 log_is= changed=api
  date() { case "$1" in +%F) echo $day ;; *) echo $hour ;; esac; }
  git() { :; }
  needed() { [ -z "$changed" ] || echo "$changed"; }
  free_gb() { echo $gb; }
  built_gb() { echo $built; }
  report() { [ $online = 1 ] || return 1; told="$told[$1 $2: $3]"; }
  run_groups() { echo "$log_is"; [ -z "$log_is" ]; }
  run_all() { run_groups; }
  see() { # WHAT WANT HEAD
    told=; look "$3" "tree-$3"
    [ "$told" = "$2" ] && echo "mac-tests, $1: ok" || { echo "mac-tests, $1: got '$told', want '$2'"; bad=1; }
  }
  is() { if eval "$2"; then echo "mac-tests, $1: ok"; else echo "mac-tests, $1: no"; bad=1; fi; }
  see "a landing" "[aaaa api: passed]" aaaa
  see "the same main again" "" aaaa
  log_is="test postflop::x ... FAILED"
  see "a failed test" "[bbbb api: FAILED: postflop::x ]" bbbb
  see "a failed test is reported once" "" bbbb
  log_is="test a::c ... a word of the test
FAILED
failures:

---- a::c stdout ----
    left: 1

failures:
    a::c

test result: FAILED. 0 passed
error: test failed, to rerun pass"
  see "a failed test that wrote something" "[b2 api: FAILED: a::c ]" b2
  log_is="error: linking with \`cc\` failed: $HOME/.theta-mac/repo/x.o, see /private/tmp/a b"
  see "it does not build" "[cccc api: NOT RUN: error: linking with \`cc\` failed: (path), see (path) b]" cccc
  log_is=
  see "tried once more" "[cccc api: passed]" cccc
  log_is="process didn't exit successfully: \`$HOME/.theta-mac/repo/theta/target/fast-test/deps/solving-1a2b\` (signal: 9, SIGKILL: kill), /x/y"
  see "a test program died" "[dddd api: NOT RUN: process didn't exit successfully: \`solving-1a2b\` (signal: 9, SIGKILL: kill), (path)]" dddd
  see "and again" "[dddd api: NOT RUN: process didn't exit successfully: \`solving-1a2b\` (signal: 9, SIGKILL: kill), (path)]" dddd
  see "not a third time" "" dddd
  log_is="test a::b ... FAILED
error: test failed, to rerun pass
error[E0308]: mismatched types
error: could not compile"
  see "one crate fails a test, another does not build" "[d2 api: NOT RUN: error[E0308]: mismatched types; FAILED: a::b ]" d2
  log_is="error: failed to write: No space left on device (os error 28)"
  see "the disk is full" "[eeee api: NOT RUN: the disk is full]" eeee
  is "with room for what is not built yet the build folder stays" '[ -d "$HOME_DIR/repo/theta/target" ]'
  built=10 log_is=
  see "less free than a run needs" "[eeee api: passed]" eeee
  is "the build folder went, and nothing else" '[ ! -e "$HOME_DIR/repo/theta/target" ] && [ -d "$HOME_DIR/repo/theta/src" ]'
  ln -s "$W/elsewhere" "$HOME_DIR/repo/theta/target"; touch "$W/elsewhere/kept"
  gb=3 changed=
  see "a landing that needs no card" "" ffff
  make_room; is "a link is not followed" '[ -f "$W/elsewhere/kept" ] && [ -L "$HOME_DIR/repo/theta/target" ]'
  rm "$HOME_DIR/repo/theta/target"; mkdir "$HOME_DIR/repo/theta/target"; mv "$HOME_DIR/repo" "$W/moved"; ln -s "$W/moved" "$HOME_DIR/repo"
  make_room; is "nor one above it" '[ -d "$W/moved/theta/target" ]'
  day=2027-01-06 hour=01
  see "before two" "" ffff
  hour=02 log_is="error: could not compile"
  see "the night" "[ffff everything: NOT RUN: error: could not compile]" ffff
  log_is=
  see "the night once more" "[ffff everything: passed]" ffff
  see "one night a day" "" ffff
  day=2027-01-07 hour=03
  see "a night without news" "" ffff
  hour=15 changed=
  see "a landing by day" "" abcd
  see "no night by day" "" abcd
  day=2027-01-08 hour=09
  see "the next night, late" "[abcd everything: passed]" abcd
  online=0 changed=api
  see "the result cannot be sent" "" sent
  online=1; run_groups() { echo again; }
  see "it is sent at the next look, without another run" "[sent api: passed]" sent
  # A run that is killed (a restart, a logout): the look ends with it.
  run_groups() { echo run >> "$W/killed"; exit 9; }
  for at in "12 api killed api" "03 '' killed everything"; do
    eval "set -- $at"; day=2027-01-08 hour=$1 changed=$2; [ $hour = 12 ] || day=2027-01-10; : > "$W/killed"
    (look $3 tree-$3); (look $3 tree-$3)
    see "$4 killed twice" "[killed $4: NOT RUN: tried twice, the last time stopped before its end]" $3
    see "$4 killed twice is told once" "" $3
    is "$4 killed twice ran twice" '[ "$(wc -l < "$W/killed" | tr -d " ")" = 2 ]'
  done
  # A disk that is really full: a write leaves an empty file, as there. (A limit on the size of a file does it, with its signal ignored.)
  rm "$HOME_DIR/repo"; mv "$W/moved" "$HOME_DIR/repo"; mkdir -p "$HOME_DIR/repo/theta/target"
  trap '' XFSZ
  fill() { gb=0; ulimit -S -f 0; }
  empty() { gb=42; ulimit -S -f unlimited; }
  rm() { command rm "$@"; case "$*" in *"/target") [ $others = 1 ] || empty ;; esac; }
  run_groups() { runs=$((runs + 1)); mkdir -p "$HOME_DIR/repo/theta/target"; fill; return 1; }
  looks() { runs=0 told=; for i in 1 2 3 4 5; do look "$1" "tree-$1" 2>/dev/null; done; }
  day=2027-01-10 hour=15 changed=api others=0
  looks full1; empty
  is "a build that fills the disk is made twice, in five looks" '[ $runs = 2 ] && [ "$told" = "[full1 api: NOT RUN: the disk is full][full1 api: NOT RUN: the disk is full]" ] && [ "$(kept tested)" = full1 ]'
  others=1; fill; looks full2; empty
  is "a disk that others fill: nothing is run, nothing is forgotten" '[ $runs = 0 ] && [ -z "$told" ] && [ "$(kept tested)" = full1 ]'
  others=0; looks full2; empty
  is "and once there is room it is" '[ $runs = 2 ] && [ "$(kept tested)" = full2 ]'
  day=2027-01-11 hour=03; looks full2; empty
  is "a night that fills the disk is made twice" '[ $runs = 2 ] && [ "$(kept night)" = "$day tree-full2" ]'
  exit $bad
)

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
    self_test_looks || bad=1
    exit $bad ;;
  --run) [ $# = 3 ] || exit 2; run_groups $(needed "$2" "$3") ;;
  --all) run_all ;;
  --watch) watch ;;
  --install) install ;;
  --uninstall) launchctl unload "$AGENT" 2>/dev/null; rm -f "$AGENT"; echo "off (its folder $HOME_DIR stays)" ;;
  -*|"") sed -n '2,17p' "$0" >&2; exit 2 ;;
  *) [ $# = 2 ] || exit 2; needed "$1" "$2" ;;
esac
