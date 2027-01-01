#!/bin/bash
# The slow solvers are for the tests: the program neither holds nor uses them (the owner, 2027-01-01: "make sure our normal program code path
# doesn't touch it and doesn't use it").
#
#   scripts/check-tests-only.sh [--self-test]
#
# Three rules:
#   1 A tests-only feature (FEATURES below) is turned on by no crate: it stands in a Cargo.toml only where it is made, in `required-features` of an
#     example, test or benchmark, and under [dev-dependencies]. Not in the [workspace.dependencies] of them all, not among the defaults, not in a dependency, not in another feature.
#   2 In the solver crates, a module or function named as such a twin (NAMES below) is compiled for tests only: a `#[cfg(..)]` with `test` in it
#     stands before it, or it is in a file or module that is.
#   3 No workflow builds programs and examples or tests in one `cargo build`: cargo then gives the programs the features of the others too, and what CI
#     tries is not what is shipped.
# What it cannot see: a slow twin under another name. Name it with one of the words.
# Exit 1 with one line per fault. Plain bash 3.2 / grep / awk; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2

# reference: the reference solver, the frozen kernels, the f64 walk. checked-kernels: every unsafe path in its safe form.
FEATURES='reference checked-kernels'
# Parts of a name in snake case.
NAMES='reference naive'

# "file: fault" for each Cargo.toml that turns one on.
turned_on() {
  awk -v features="$FEATURES" '
    BEGIN { n = split(features, feature, " ") }
    /^\[/ { table = $0 }
    { sub(/(^|[ \t])#.*/, "") }
    table ~ /dev-dependencies/ { next }
    /^ *required-features *=/ { next }
    { for (i = 1; i <= n; i++) if ($0 ~ "[\"\047]([a-z0-9_-]+[?]?/)?" feature[i] "[\"\047]") print FILENAME ": " table " turns on \"" feature[i] "\", which is for tests only" }
  ' "$@"
}

# "file:line: fault" for each twin that a program would hold.
compiled_in() {
  awk -v names="$NAMES" '
    BEGIN { n = split(names, name, " ") }
    FNR == 1 { skip = 0; pending = 0 }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^ *\/\// { next }
    /^ *#\[cfg\((any\(|all\()?test[,)]/ { pending = 1; whole = ($0 ~ /^#/); next }
    pending && /^ *#/ { next }
    pending { pending = 0; if (whole && $0 ~ /\{ *$/) skip = 1; next }
    /^ *(pub *(\([^)]*\))? +)?((const|async|unsafe|extern( +"[^"]*")?) +)*(mod|fn) / {
      item = $0; sub(/^ *(pub *(\([^)]*\))? +)?((const|async|unsafe|extern( +"[^"]*")?) +)*(mod|fn) +/, "", item); sub(/[^A-Za-z0-9_].*/, "", item)
      for (i = 1; i <= n; i++) if (index("_" item "_", "_" name[i] "_")) print FILENAME ":" FNR ": " item " is compiled into the program: put #[cfg(any(test, feature = \"reference\"))] before it"
    }' "$@"
}

# "file:line: fault" for each `cargo build` of a workflow that builds both (`--examples` or `--tests` alone builds no program).
built_together() {
  awk '/^ *#/ { next }
    /cargo build/ && /--(examples?|tests?|benches|all-targets)([^a-z-]|$)/ && (/--bins?([^a-z-]|$)/ || /--all-targets/) {
      print FILENAME ":" FNR ": builds the programs together with tests or examples, which turn tests-only features on in them: two commands" }' "$@"
}

if [ "${1:-}" = --self-test ]; then
  T=$(mktemp -d "${TMPDIR:-/tmp}/check_tests_only.XXXXXX"); trap 'rm -rf "$T"' EXIT
  cat > "$T/Cargo.toml" <<'X'
[features]
default = ["reference"]
fast = ["theta-postflop/reference"]
faster = ["theta-postflop?/reference"]
reference = []
# "reference"
[dependencies]
theta-postflop = { path = "../theta-postflop", features = ["checked-kernels"] }
theta-preflop = { path = "../theta-preflop", features = ['reference'] }
[workspace.dependencies]
theta-postflop = { path = "crates/theta-postflop", features = ["reference"] }
[dev-dependencies]
theta-postflop = { path = "../theta-postflop", features = ["reference"] }
[[example]]
required-features = ["reference"]
X
  cat > "$T/a.rs" <<'X'
// mod reference;
mod reference;
#[cfg(any(test, feature = "reference"))]
pub mod reference;
fn preference() {}
impl Game {
    #[cfg(test)]
    #[inline]
    fn sweep_reference(&self) {}
    pub fn iterate_reference(&mut self) {}
}
#[cfg(feature = "gpu")]
fn naive_sum() {}
pub const fn naive_a() {}
pub unsafe fn naive_b() {}
pub(in crate::solver) fn naive_c() {}
#[cfg(test)]
mod tests {
    fn naive() {}
}
X
  cat > "$T/ci.yml" <<'X'
        # cargo build --bins --examples
        run: cargo build --workspace
        run: cargo build --workspace --examples
        run: cargo build --workspace --lib --bins --examples
        run: cargo build --all-targets
X
  got="$(turned_on "$T/Cargo.toml" | sed 's/.*toml: //; s/ turns.*//' | tr '\n' ' ')$(compiled_in "$T/a.rs" | sed 's/.*a\.rs:\([0-9]*\):.*/\1/' | tr '\n' ' ')$(built_together "$T/ci.yml" | cut -d: -f2 | tr '\n' ' ')"
  [ "$got" = "[features] [features] [features] [dependencies] [dependencies] [workspace.dependencies] 2 10 13 14 15 16 4 5 " ] && echo "tests-only code in a program found, in tests not: ok" || { echo "self-test: $got"; exit 1; }
  exit 0
fi

FAULTS=$(turned_on Cargo.toml crates/*/Cargo.toml
  built_together .github/workflows/*.yml
  compiled_in $(find crates/theta-postflop/src crates/theta-preflop/src -name '*.rs' | grep -v -e '_tests\.rs$' -e '/tests\.rs$' -e '/tests/' -e '/reference/' -e '/reference\.rs$' | sort))
[ -z "$FAULTS" ] || { printf '%s\n' "$FAULTS"; exit 1; }
