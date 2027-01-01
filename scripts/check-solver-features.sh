#!/bin/bash
# Nothing but the solver in the solver (the owner, 2027-01-01: "Nothing is in the solver code. They should be on top.").
#
#   scripts/check-solver-features.sh [--self-test | --found]     (--found: what is there now, "file name")
#
# theta-postflop and theta-preflop solve a game and answer questions about it. A feature (what a page or an operation does with the answers)
# sits on top, in theta-study, theta-play or a crate of its own (docs/reference/solver-and-features.md). That they depend on no crate
# above them is group 1 of check-arch.sh. This finds a feature that is written inside them: a file, module, function, type or constant
# named with one of the features' words (WORDS below), outside tests, comments and texts.
# What still waits for its move stands in scripts/solver_features_waiting.txt, which may only get shorter: a file that is not on it, or
# more names than it says, fails; fewer also (lower the number), and so does a list that is longer than main's.
# What it cannot see: a feature under a name without such a word (a new feature adds its word here), and one that is only a field or a variant.
# Exit 1 with one line per fault. Plain bash 3.2 / grep / awk; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2
LIST=scripts/solver_features_waiting.txt

# The features' words, as parts of a name in snake case: `WhySplit` and `why_split` are both found by `why`.
WORDS='
why            the WHY view: why a hand bets
trust          trust the read: how far a read of a player is believed
trusted        the same
rnr            the same by the name of its method, Restricted Nash Response
exploit        the exploit view and its tools (exploitability, how exact a solve is, is another word)
ladder         exploit ladders
leak           the leaks a ladder puts in
player_model   player models
model_lock     the same: a model put on every decision of a player
play_matrix    the one-street solver of Play vs theta
practice       Practice
quiz           quizzes
grade          how good a choice was: Play, Practice, My Hands
graded         the same
review         the review of hands somebody played
my_hands       My Hands
line_stats     statistics of the lines a hand takes
linestats      the same
rangetools     the range tools page
rare           lines the solution never plays, and the words for them
bubble         the bubble factor table
unbeaten       the hands a tool never folds when it has to reach a frequency
flop_report    flop reports
'

# "file name" for each name in FILE... that holds a word, and "file (the file)" for a file whose own name does. (`Why` alone is English: why a
# solve stopped.)
names() {
  printf '%s\n' "$WORDS" | awk 'NF {print $1}' | awk '
    function snake(s) { while (match(s, /[a-z0-9][A-Z]/)) s = substr(s, 1, RSTART) "_" substr(s, RSTART + 1); return "_" tolower(s) "_" }
    function named(s,   i) { s = snake(s); gsub(/[^a-z0-9]/, "_", s); for (i in word) if (index(s, "_" i "_")) return 1; return 0 }
    NR == FNR { word[$1] = 1; next }
    FNR == 1 { skip = 0; pending = 0; n = FILENAME; sub(/.*\/src\//, "", n); sub(/\.rs$/, "", n); if (named(n)) print FILENAME, "(the file)" }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^#\[cfg\((all\()?test/ { pending = 1; next }
    pending && /^#/ { next }
    pending { pending = 0; if ($0 ~ /\{ *$/) skip = 1; next }
    /^ *\/\// { next }
    {
      line = $0
      while (match(line, /(^|[^A-Za-z0-9_])(mod|fn|struct|enum|trait|type|const|static) +[A-Za-z_][A-Za-z0-9_]*/)) {
        item = substr(line, RSTART, RLENGTH); line = substr(line, RSTART + RLENGTH); sub(/.* /, "", item)
        if (named(item) && item !~ /^Why$/) print FILENAME, item
      }
    }' - "$@"
}

if [ "${1:-}" = --self-test ]; then
  T=$(mktemp -d "${TMPDIR:-/tmp}/check_features.XXXXXX"); trap 'rm -rf "$T"' EXIT
  mkdir -p "$T/src/nash"
  cat > "$T/src/solver.rs" <<'X'
//! mod why: a comment names what it likes.
pub mod why;
fn exploitability() { let why = refusal("trust the read"); }
pub struct WhySplit { trust: f64 }
impl Game { pub fn set_trust(&mut self) {} }
fn play_the_average() {}
const LADDER: u8 = 1;
struct LineStats;
#[cfg(test)]
mod tests {
    fn says_why() {}
}
X
  echo 'fn swap() {}' > "$T/src/nash/rnr.rs"
  echo 'fn upgrade() {}' > "$T/src/whyever.rs"
  got=$(names "$T/src/solver.rs" "$T/src/nash/rnr.rs" "$T/src/whyever.rs" | sed -e 's/.*src.//' -e 's/ .*//' | sort | uniq -c | awk '{printf "%s %s, ", $2, $1}')
  [ "$got" = "nash/rnr.rs 1, solver.rs 5, " ] && echo "features' names found, the solver's own not: ok" || { echo "self-test: $got"; exit 1; }
  exit 0
fi

found() { names $(find crates/theta-postflop/src crates/theta-preflop/src -name '*.rs' | grep -v -e '_tests\.rs$' -e '/tests\.rs$' -e '/tests/' | sort); }
[ "${1:-}" = --found ] && { found; exit 0; }
places() { grep -v -e '^#' -e '^ *$' | awk -F' *[|] *' '{print $1 " " $2}'; }
BASE=$(git merge-base HEAD origin/main 2> /dev/null || git merge-base HEAD main 2> /dev/null)
OLD=$(git show "$BASE:./$LIST" 2> /dev/null | places)
FAULTS=$({
  found | awk '{print $1}' | sort | uniq -c | awk '{print "found " $2 " " $1}'
  places < "$LIST" | sed 's/^/listed /'
  echo "$OLD" | sed 's/^/old /'
} | awk '
  NF < 3 { next }
  $1 == "found" { found[$2] = $3 }
  $1 == "listed" { if ($2 in listed) print $2 ": twice on the list"; listed[$2] = $3; all += $3 }
  $1 == "old" { before = 1; old += $3 }
  END {
    for (f in found) if (!(f in listed)) print f ": " found[f] " names of a feature in the solver: it belongs on top (docs/reference/solver-and-features.md)"
      else if (found[f] > listed[f]) print f ": " found[f] " names of a feature, the list allows " listed[f] ": what is new belongs on top (docs/reference/solver-and-features.md)"
      else if (found[f] < listed[f]) print f ": only " found[f] " names now: lower the number on scripts/solver_features_waiting.txt"
    for (f in listed) if (!(f in found)) print f ": no feature there any more: take it off scripts/solver_features_waiting.txt"
    if (before && all > old) print "features that wait in the solver: " all " names, " old " on main: they may only get fewer"
  }' | sort)
[ -z "$FAULTS" ] || { printf '%s\n' "$FAULTS"; exit 1; }
