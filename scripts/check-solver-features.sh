#!/bin/bash
# Nothing but the solver in the solver (the owner, 2027-01-01: "Nothing is in the solver code. They should be on top.").
#
#   scripts/check-solver-features.sh [--self-test | --found | --base REF]     (--found: what is there now; REF: what the list is compared with,
#                                                                             where this branch left main unless told)
#
# theta-postflop and theta-preflop solve a game and answer questions about it. A feature (what a page or an operation does with the answers)
# sits on top, in theta-study, theta-play or a crate of its own (docs/reference/solver-and-features.md). That they depend on no crate
# above them is group 1 of check-arch.sh. This finds a feature that is written inside them: a file, module, function, type or constant
# named with one of the features' words (WORDS below), outside tests, comments and texts.
# What still waits for its move stands in scripts/solver_features_waiting.txt, which may only get shorter: a file that is not on it, or
# more names than it says, fails; fewer also (lower the number). So does a file that main's list does not have, or a number above main's.
# Where main is not there (CI's checkouts have one commit) it says so; CI's lint job has the whole history and compares.
# What it cannot see: a feature under a name without such a word (a new feature adds its word here), and one that is only a field or a variant.
# Exit 1 with one line per fault. Plain bash 3.2 / grep / awk; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2
LIST=scripts/solver_features_waiting.txt

# The features' words, anywhere in a name once it is in snake case: `WhySplit`, `why_split` and `whys` are all found by `why`.
WORDS='
why            the WHY view: why a hand bets
trust          trust the read: how far a read of a player is believed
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
# Words of the solver's own that hold one of those.
OWN='
exploitabilit  how exact a solve is: exploitability, exploitabilities
exploitative   the best response put in the place of a strategy (`install_exploitative`)
preview        a tree shown before it is solved
upgrade        not a grade
degrade        the same
'

# "file<tab>name<tab>place: line" for each name in FILE... that holds a word, and for a file whose own name or folder does. (`Why` alone is English:
# why a solve stopped.)
names() {
  { printf '%s\n' "$WORDS" | awk 'NF {print "word", $1}'; printf '%s\n' "$OWN" | awk 'NF {print "own", $1}'; } | awk '
    function snake(s) { while (match(s, /[a-z0-9][A-Z]/)) s = substr(s, 1, RSTART) "_" substr(s, RSTART + 1); return tolower(s) }
    function named(s,   i) {
      s = snake(s); gsub(/[^a-z0-9]/, "_", s)
      for (i in own) gsub(i, "", s)
      for (i in word) if (index(s, i)) return 1
      return 0
    }
    function found(name, where) { print FILENAME "\t" name "\t" where }
    NR == FNR { if ($1 == "own") own[$2] = 1; else word[$2] = 1; next }
    FNR == 1 { skip = 0; pending = 0; n = FILENAME; sub(/.*\/src\//, "", n); sub(/\.rs$/, "", n); if (named(n)) found("(the file)", FILENAME) }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^#\[cfg\((all\()?test/ { pending = 1; next }
    pending && /^#/ { next }
    pending { pending = 0; if ($0 ~ /\{ *$/) skip = 1; next }
    /^ *\/\// { next }
    {
      line = $0
      while (match(line, /(^|[^A-Za-z0-9_])(mod|fn|struct|enum|trait|type|const|static) +[A-Za-z_][A-Za-z0-9_]*/)) {
        item = substr(line, RSTART, RLENGTH); line = substr(line, RSTART + RLENGTH); sub(/.* /, "", item)
        if (named(item) && item !~ /^Why$/) { text = $0; sub(/^ +/, "", text); found(item, FILENAME ":" FNR ": " text) }
      }
    }' - "$@"
}

# The faults between what is found (FOUND, as `names` says it), the list (LISTED, "file number") and main's list (MAIN, the same; empty: main has none).
faults() {
  awk -F'\t' '
    FILENAME == ARGV[1] { found[$1]++; lines[$1] = lines[$1] "\n" $3 " (" $2 ")"; next }
    { split($0, x, " ") }
    x[1] == "" { next }
    FILENAME == ARGV[2] { if (x[1] in listed) print x[1] ": twice on the list"; listed[x[1]] = x[2]; next }
    { main[x[1]] = x[2]; compare = 1 }
    END {
      page = "what is new belongs on top (docs/reference/solver-and-features.md)"
      for (f in found) if (found[f] > listed[f] + 0) print f ": " found[f] " names of a feature in the solver, the list allows " listed[f] + 0 ": " page lines[f]
        else if (found[f] < listed[f]) print f ": only " found[f] " names now: lower the number on scripts/solver_features_waiting.txt"
      for (f in listed) if (!(f in found)) print f ": no feature there any more: take it off scripts/solver_features_waiting.txt"
      if (compare) for (f in listed) if (listed[f] > main[f] + 0) print f ": the list allows " listed[f] " names, " main[f] + 0 " on main: " page
    }' "$@"
}

if [ "${1:-}" = --self-test ]; then
  T=$(mktemp -d "${TMPDIR:-/tmp}/check_features.XXXXXX"); trap 'rm -rf "$T"' EXIT
  mkdir -p "$T/src/nash" "$T/src/quizzes"
  cat > "$T/src/solver.rs" <<'X'
//! mod why: a comment names what it likes.
pub mod why;
fn exploitability() { let why = refusal("trust the read"); }
pub struct WhySplit { trust: f64 }
impl Game { pub fn set_trust(&mut self) {} }
fn play_the_average() {}
fn install_exploitative() {}
struct PlayerModels;
enum Trusted {}
fn grades() {}
const LADDER: u8 = 1;
struct LineStats;
#[cfg(test)]
mod tests {
    fn says_why() {}
}
X
  echo 'fn swap() {}' > "$T/src/nash/rnr.rs"
  echo 'fn upgrade() {}' > "$T/src/nash/preview.rs"
  echo 'fn ask() {}' > "$T/src/quizzes/one.rs"
  got=$(names "$T/src/solver.rs" "$T/src/nash/rnr.rs" "$T/src/nash/preview.rs" "$T/src/quizzes/one.rs" | sed -e 's/	.*//' -e 's/.*src.//' | sort | uniq -c | awk '{printf "%s %s, ", $2, $1}')
  [ "$got" = "nash/rnr.rs 1, quizzes/one.rs 1, solver.rs 8, " ] && echo "features' names found, the solver's own not: ok" || { echo "self-test: $got"; exit 1; }
  # a.rs as it was, b.rs in the place of c.rs (the same total), d.rs with one more than main allowed.
  printf 'a.rs\twhy\ta.rs:1: fn why\nb.rs\twhy\tb.rs:1: fn why\nd.rs\twhy\td.rs:1: fn why\nd.rs\twhys\td.rs:2: fn whys\n' > "$T/found"
  printf 'a.rs 1\nb.rs 1\nd.rs 2\n' > "$T/listed"; printf 'a.rs 1\nc.rs 2\nd.rs 1\n' > "$T/main"; printf 'a.rs 1\nd.rs 1\n' > "$T/short"
  got=$(faults "$T/found" "$T/listed" "$T/main" | cut -d: -f1 | sort | tr '\n' ' ')$(faults "$T/found" "$T/short" /dev/null | sort | cut -d: -f1,2 | tr '\n' ' ')
  [ "$got" = "b.rs d.rs b.rs: 1 names of a feature in the solver, the list allows 0 b.rs:1 d.rs: 2 names of a feature in the solver, the list allows 1 d.rs:1 d.rs:2 " ] \
    && echo "a new name, and one in the place of another: ok" || { echo "self-test: $got"; exit 1; }
  exit 0
fi

found() { names $(find crates/theta-postflop/src crates/theta-preflop/src -name '*.rs' | grep -v -e '_tests\.rs$' -e '/tests\.rs$' -e '/tests/' | sort); }
[ "${1:-}" = --found ] && { found; exit 0; }
places() { grep -v -e '^#' -e '^ *$' | awk -F' *[|] *' '{print $1 " " $2}'; }
T=$(mktemp -d "${TMPDIR:-/tmp}/check_features.XXXXXX"); trap 'rm -rf "$T"' EXIT
if [ "${1:-}" = --base ]; then BASE=$(git rev-parse -q --verify "$2^{commit}") || { echo "no commit $2 here to compare the list with"; exit 2; }
else BASE=$(git merge-base HEAD origin/main 2> /dev/null || git merge-base HEAD main 2> /dev/null); fi
[ -n "$BASE" ] || echo "note: main is not here, so the list was not compared with main's (CI's lint job does)"
found > "$T/found"; places < "$LIST" > "$T/listed"; : > "$T/main"
[ -z "$BASE" ] || git show "$BASE:./$LIST" 2> /dev/null | places > "$T/main"
FAULTS=$(faults "$T/found" "$T/listed" "$T/main")
[ -z "$FAULTS" ] || { printf '%s\n' "$FAULTS"; exit 1; }
