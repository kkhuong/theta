#!/bin/bash
# The words of a .theta file are fields of a struct, known to one module per kind of file (docs/reference/theta-format.md; the owner, 2026-12-29:
# "There should only be 1 place", "settings should not be looked up by text").
#
#   scripts/check-file-words.sh [--self-test | --found]     (--found: what is there now, "file lines")
#
# Finds every line outside tests that looks into a file's words by text (`meta["..."]`, `settings.get("...")`, `["eqpost"]`, ...) and compares with
# scripts/file_words_places.txt: a line in a file that is not on it, or more than it says, fails; fewer also (lower the number, so that nothing grows
# back). What it cannot see: such words under another variable's name that no other file's words share; add the name to `looks` here.
# Exit 1 with one line per fault. Plain bash 3.2 / grep / awk; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2
LIST=scripts/file_words_places.txt

# The lines of FILE... that look a word up, as "file line", without tests and comments.
looks() {
  awk '
    FNR == 1 { skip = 0; pending = 0 }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^#\[cfg\((all\()?test/ { pending = 1; next }
    pending && /^#/ { next }
    pending { pending = 0; if ($0 ~ /\{ *$/) skip = 1; next }
    /^ *\/\// { next }
    /(^|[^A-Za-z_])(meta|settings|spec|state|kept|typed|contents)(\(\)|\)|\?)*\[/ ||
    /(^|[^A-Za-z_])(meta|settings|spec|state)(\(\)|\)|\?)*\.(get|get_mut|pointer|pointer_mut|remove|shift_remove)\(/ ||
    /\["(settings|fingerprint|eqpre|eqpost|played_as_model|trusted_read|locked_by_commands|averages_restart|dead_rivers|written_as|suit_twins|random_state|pot_worth|solved_with|may_be_passed_over|accuracy_pct|reached_pct|handdata|eqmodel)"\]/ ||
    /(get|get_mut|pointer|pointer_mut)\("(\/?settings|fingerprint|eqpre|eqpost|played_as_model|trusted_read|pot_worth|random_state|handdata|eqmodel)/ { print FILENAME, FNR }
  ' "$@"
}

# (theta tune keeps settings of its own, of the machine.)
files() {
  for c in theta-runtime theta-save theta-postflop theta-hrc theta-study theta-api theta-server theta-cli; do find "crates/$c/src" -name '*.rs'; done |
    grep -v -e '/tune/' -e '/tuning\.rs$' -e '_tests\.rs$' -e '/tests\.rs$' -e '/reference/' -e '/datagen/' | sort
}

if [ "${1:-}" = --self-test ]; then
  T=$(mktemp -d "${TMPDIR:-/tmp}/check_words.XXXXXX"); trap 'rm -rf "$T"' EXIT
  cat > "$T/a.rs" <<'X'
fn f() {
    // meta["storage"]
    let a = index.meta["storage"].as_str();
    let b = settings.get("stale");
    let c = v["pot_worth"].clone();
    let d = index.settings()["spot"].clone();
    let e = out["state"].clone();
    let e = words.iterations;
}
#[cfg(test)]
mod tests {
    fn t() { let a = meta["storage"]; }
}
fn after() { spec["pot"] = 1.into(); }
X
  got=$(looks "$T/a.rs" | awk '{print $2}' | tr '\n' ' ')
  if [ "$got" = "3 4 5 6 14 " ]; then echo "self-test: ok"; else echo "self-test: lines $got, not 3 4 5 6 14"; exit 1; fi
  exit 0
fi

FOUND=$(looks $(files) | awk '{n[$1]++} END {for (f in n) print f, n[f]}' | sort)
[ "${1:-}" = --found ] && { echo "$FOUND"; exit 0; }
printf '%s\n' "$FOUND" | awk -v list="$LIST" '
  BEGIN {
    while ((getline line < list) > 0) {
      if (line ~ /^#/ || line ~ /^ *$/) continue
      split(line, p, / *\| */)
      if (p[3] == "") { print list ": " p[1] ": no reason"; bad = 1 }
      allowed[p[1]] = p[2]
    }
  }
  NF == 2 {
    seen[$1] = 1
    if (!($1 in allowed)) { print $1 ": " $2 " lines look a file'"'"'s words up by text: take a field of the struct (bash scripts/check-file-words.sh --found)"; bad = 1 }
    else if ($2 > allowed[$1]) { print $1 ": " $2 " lines look a file'"'"'s words up by text, " allowed[$1] " may (" list ")"; bad = 1 }
    else if ($2 < allowed[$1]) { print $1 ": " $2 " lines are left, the list says " allowed[$1] ": lower it (" list ")"; bad = 1 }
  }
  END { for (f in allowed) if (!(f in seen)) { print f ": none left, take it off the list (" list ")"; bad = 1 } exit bad }
'
