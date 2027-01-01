#!/bin/bash
# A spot is set up in one place (docs/ARCHITECTURE.md; the owner, 2026-12-26: no second setup beside the shared one).
#
#   scripts/check-setup.sh [--self-test | --found]     (--found: what is there now, "file what lines")
#
# Finds every line outside tests that gives a postflop solver its tree, rake, payoffs, bunching or trust, or that makes a hand before the flop (its
# solver, the hands after it that its stacks are valued by; outside the preflop engine, and in its review of hands, its table too), and compares with
# scripts/setup_places.txt: a line in a file that is not on it, or more than it says, fails; fewer also (lower the number, so
# that nothing grows back). Places of their own ("own") may only get fewer against main. What it cannot see: a setting that
# reaches a solver under a new function's name; add such a name to `kinds` here.
# Exit 1 with one line per fault. Plain bash 3.2 / grep / awk; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2
LIST=scripts/setup_places.txt

# The lines of FILE... that set something up, as "file what", without tests and comments.
kinds() {
  awk '
    FNR == 1 { skip = 0; pending = 0 }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^#\[cfg\((all\()?test/ { pending = 1; next }
    pending && /^#/ { next }
    pending { pending = 0; if ($0 ~ /\{ *$/) skip = 1; next }
    /^ *\/\// { next }
    /(^|[^A-Za-z_])(crate::)?M?Game::(new|new_with|new_compressed|with_options|with_dead_rivers)\(/ || /build_tree"/ || /\.game\((Default::default\(\)|[A-Za-z_:]+), / || /(^|[^A-Za-z_])Game::build\(.*, (&?how|&([a-z_]+::)*Build(::| \{))/ || /\.game\((&?how|&([a-z_]+::)*Build(::| \{))/ || /(^|[^A-Za-z_])Engine::new\(/ { print FILENAME, "game" }
    /(^|[^A-Za-z_])TreeConfig \{/ && !/(struct|impl|for|->|let) ([a-z_]+::)*TreeConfig \{/ || /\.set_tree_inputs\(/ || /tree_config_mut\(/ || /TreeConfig::default\(/ || /"set_(pot|eff_stack|board|bet_sizes|cap|allin_threshold|range)[ "]/ { print FILENAME, "tree" }
    /\.(set_terminal_values|set_terminal_values_less|set_icm|set_utility)\(/ || /\.payoff = / || /(^|[^_a-z.])set_payoffs\(/ || /Payoffs::(new|build|seat)\(/ || /(^|[^A-Za-z_])PayoffModel::new\(/ || /(^|[^A-Za-z_])PayoffModel \{/ && !/(struct|impl|for|->) ([a-z_]+::)*PayoffModel \{/ { print FILENAME, "payoffs" }
    /\.(set_bunching|restore_bunching|set_bunching_effect)\(/ || /(^|[^_a-z])bunching::set\(/ { print FILENAME, "bunching" }
    /\.(set_trust|set_trust_level|clear_trust)\(/ { print FILENAME, "trust" }
    /(^|[^A-Za-z_])(McSolver|Solver|ThresholdSolver)::(new|with_rules|with_postflop|with_subtree|from_tree)\(/ { print FILENAME, "hand" }
    /(^|[^A-Za-z_])(fgs::)?Calculator::new\(/ { print FILENAME, "values" }
    /(^|[^A-Za-z_])HandSetup::new\(/ && (FILENAME !~ /theta-preflop/ || FILENAME ~ /fgs\/review/) { print FILENAME, "table" }
    /\.rake_(folds|fraction|cap)( = |\()/ || /(^|[^_a-z])set_rake[ (]/ || /\.put_on\(/ { print FILENAME, "rake" }
  ' "$@"
}

if [ "${1:-}" = --self-test ]; then
  T=$(mktemp -d "${TMPDIR:-/tmp}/check_setup.XXXXXX"); trap 'rm -rf "$T"' EXIT
  cat > "$T/a.rs" <<'X'
fn f() -> TreeConfig {
    // g.set_icm(a)
    g.set_icm(a);
    let c = TreeConfig { pot };
}
#[cfg(test)]
mod tests {
    fn t() { g.set_bunching(b); }
}
fn after() { g.set_trust(0, p); }
fn others(e: &mut Engine) {
    let mut c = TreeConfig::default();
    e.cmd("set_pot 0 0 50");
    e.cmd("build_tree");
    g.rake_fraction = 0.05;
    g.payoff = Some(x);
    bunching::set(b, board, e);
}
fn payoff(pot: f64) -> PayoffModel {
    PayoffModel { pot }
}
fn review() { let c = Calculator::new(a); let s = ThresholdSolver::new(b); }
fn hand() { let s = Solver::with_rules(b, HandSetup::new(c)); }
fn own(s: Spot) { let g = s.game(options, None); r.put_on(&mut g); }
fn many(s: Spot, how: &Build) {
    let g = s.game(how);
    let g = s.game(&Build::without_bunching(k, m, None));
    let g = Game::build(t, r, p, how);
    let g = Game::build(cfg, &ranges, &payoff, &how);
    let g = Game::build(cfg, &ranges, &payoff, &Build::without_bunching(k, m, None));
    let g = s.game(&how);
    let e = spot.engine.game(|g| g.ev());
}
X
  got=$(kinds "$T/a.rs" | sed 's/.* //' | tr '\n' ' ')
  [ "$got" = "payoffs tree trust tree tree game rake payoffs bunching payoffs hand values hand table game rake game game game game game game " ] && echo "setup lines found, tests and comments not: ok" || { echo "self-test: $got"; exit 1; }
  exit 0
fi

# (Checks that must not share the code they check: the reference solver and theta-check.)
# An examples folder is one place: its programs are checks and benchmarks, counted together.
found() { find crates/*/src crates/*/examples -name '*.rs' -not -path '*/target*' |
  grep -v -e '_tests\.rs$' -e '/tests\.rs$' -e '/tests/' -e '/reference/' -e '^crates/theta-check/' | sort |
  while read -r f; do kinds "$f"; done | sed -E 's#^(crates/[a-z-]+/examples)/[^ ]*#\1#' | sort | uniq -c | awk '{print $2 " " $3 " " $1}'; }
[ "${1:-}" = --found ] && { found; exit 0; }
FOUND=$(found)
places() { grep -v -e '^#' -e '^ *$' | awk -F' *[|] *' '{print $1 " " $2 " " $3 " " $4}'; }
BASE=$(git merge-base HEAD origin/main 2> /dev/null || git merge-base HEAD main 2> /dev/null)
OLD=$(git show "$BASE:./$LIST" 2> /dev/null | places)
{
  echo "$FOUND" | sed 's/^/found /'
  places < "$LIST" | sed 's/^/listed /'
  echo "$OLD" | sed 's/^/old /'
} | awk '
  NF < 4 { next }
  { k = $2 " " $3 }
  $1 == "found" { found[k] = $4 }
  $1 == "listed" { if ((k, $5) in who) print k ": twice on the list as " $5; who[k, $5] = 1; listed[k] += $4; if ($5 !~ /^(setup|engine|pio|check|matrix|own)$/) print k ": who is " $5 "?"; if ($5 == "own") own += $4 }
  $1 == "old" { before = 1; if ($5 == "own") then += $4 }
  END {
    for (k in found) if (!(k in listed)) print k ": sets a spot up by itself: go through theta-study/src/spots/resolved.rs (scripts/setup_places.txt)"
      else if (found[k] > listed[k]) print k ": " found[k] " lines, the list allows " listed[k] ": go through the one setup"
      else if (found[k] < listed[k]) print k ": only " found[k] " lines now: lower the number on scripts/setup_places.txt"
    for (k in listed) if (!(k in found)) print k ": nothing there any more: take it off scripts/setup_places.txt"
    if (before && own > then) print "places with a setup of their own: " own " lines, " then " on main: they may only get fewer"
  }' | sort > "${TMPDIR:-/tmp}/check_setup.$$"
cat "${TMPDIR:-/tmp}/check_setup.$$"
N=$(wc -l < "${TMPDIR:-/tmp}/check_setup.$$" | tr -d ' '); rm -f "${TMPDIR:-/tmp}/check_setup.$$"
[ "$N" = 0 ]
