#!/bin/bash
# What was cleaned up does not grow back (the owner, 2026-12-30: "as we continue to work, we dont introduce new code quality issues").
#
#   scripts/check-repeats.sh [--self-test | --found | --lower]     (--found: the counts now; --lower: write the smaller ones into the list)
#
# Counts, crate by crate, what should be a field, an enum or one shared list, and compares with scripts/repeats_counts.txt. More than there fails:
#   lookup     a value read by text (`answer["ev"]`, `.get("ev")`, `.pointer(..)`): read a struct's field instead
#   word       a choice compared by text (`x == "cpu"`, a match arm `"cpu" =>`): an enum, read once where the text comes in
#   positions  a list of positions written out: ask the one that is there (theta-cards/src/positions.rs, not counted)
#   string-error  an error that is a text (`Result<_, String>`): theta_runtime::error.
#              Counted in every crate. A crate at 0 is converted; with the last one theta-runtime/src/error/bridge.rs goes, and this count.
#   copied     lines that stand in a copy, of every crate and of the app's js (scripts/check-copies.mjs --counts; --list shows them): make them one.
#              COPIED_MAY more pass, for a mend of both of two old copies; a new copy is told by name there
#   one-letter  a name of one letter, where it is made: a local variable, a parameter of a function or a closure; of every crate and of the app's js
#              (scripts/one-letter.mjs --counts; --list shows them): give it a word, the poker word where there is one. Right as they are, and not
#              counted: the index of a loop of about five lines, and the letters of a formula whose comment says `where b = bet, p = pot`
# And one that is 0 in every crate, tests in src/ too:
#   variable   a THETA_ variable read past the one table (crates/theta-runtime/src/environment.rs): give it a row there
#   lost code  an error type with a code that is made a text of (scripts/lost-codes.mjs): .context(..) or ? keep the code
# Fewer is fine: run --lower with the change, so that it stays. A number goes up only with a reason in the commit message; one that is higher than on
# origin/main is shown ("note:", no fault). Not counted: tests, tuning
# and the crates whose words are another program's (theta-pio, theta-hrc, theta-history). It counts lines, it doesn't judge them: the reader does.
# Exit 1 with one line per fault. Plain bash 3.2 / awk, and node for the copies and the letters; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2
LIST=scripts/repeats_counts.txt
COPIED_MAY=10

# "kind" once for each line of FILE... that is one, without tests and comments.
kinds() {
  awk '
    FNR == 1 { skip = 0; pending = 0 }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^#\[cfg\((all\()?test/ { pending = 1; next }
    pending && /^#/ { next }
    pending { pending = 0; if ($0 ~ /\{ *$/) skip = 1; next }
    /^ *\/\// { next }
    # (`out["ev"] = ...` writes an answer; it reads nothing.)
    { read = $0; sub(/^ *[A-Za-z_.]+(\["[a-z_]+"\])+ = /, "", read) }
    read ~ /[A-Za-z_)?\]]\["[a-z_]+"\]/ || read ~ /\.(get|get_mut)\("[a-z_]+"\)/ || read ~ /\.pointer(_mut)?\(/ { print "lookup" }
    /(==|!=) "[a-z_]+"/ || /^ *(\| )?"[a-z_+0-9-]+"( \| "[^"]+")* =>/ { print "word" }
    /"(LJ|HJ)", *"(HJ|CO)", *"(CO|BTN|BU)"/ { print "positions" }
    /Result<.*, String>/ { print "string-error" }
  ' "$@" /dev/null
}

# Fails where the copies or the letters could not be counted: no count is not none. (Those two beside the rest: they take the longest.)
counts() {
  node scripts/check-copies.mjs --counts > "$T/copied" & copied=$!
  node scripts/one-letter.mjs --counts > "$T/letters" & letters=$!
  for d in crates/*/; do
    c=$(basename "$d")
    [ -d "crates/$c/src" ] || continue
    # (The bridge itself is where they meet.)
    files=$(find "crates/$c/src" -name '*.rs' | grep -v -e '_tests\.rs$' -e '/tests\.rs$' -e '/tests/' -e '/error/bridge\.rs$' | sort)
    kinds $files | grep -x string-error | sort | uniq -c | awk -v c="$c" '{ print c, $2, $1 }'
  done
  for d in crates/*/; do
    c=$(basename "$d")
    case $c in theta-pio | theta-hrc | theta-history) continue ;; esac
    [ -d "crates/$c/src" ] || continue
    files=$(find "crates/$c/src" -name '*.rs' | grep -v -e '/tune/' -e '/tune\.rs$' -e '/tuning\.rs$' -e '_tests\.rs$' -e '/tests\.rs$' -e '/reference/' -e '/theta-cards/src/positions\.rs$' | sort)
    [ -n "$files" ] || continue
    # (No path of the repository holds a space.)
    kinds $files | grep -vx string-error | sort | uniq -c | awk -v c="$c" '{ print c, $2, $1 }'
  done
  wait $copied && wait $letters && cat "$T/copied" "$T/letters"
}

# A fault for each line under the folders $@ that reads a THETA_ variable by itself. (The table's own file makes the names.)
variables() {
  grep -rnE '(^|[^_])var(_os)?\( *"THETA_' "$@" --include=*.rs | grep -vE '^[^:]+:[0-9]+: *//' |
    awk -F: '{ print $1 ":" $2 ": reads a THETA_ variable by itself: give it a row in crates/theta-runtime/src/environment.rs (scripts/check-repeats.sh)" }'
}

# Faults of the counts in FILE $1 against the list in FILE $2.
faults() {
  awk -v may="$COPIED_MAY" 'NR == FNR { if ($0 !~ /^#/ && NF) most[$1 " " $2] = $3; next }
    $3 > most[$1 " " $2] + ($2 == "copied" ? may : 0) { print $1 ": " $3 " of \"" $2 "\", " most[$1 " " $2] + 0 " allowed: " ($2 == "one-letter" ? "give it a word (node scripts/one-letter.mjs --list " $1 ")" : "use a field, an enum or the one list (scripts/check-repeats.sh says which)") }' "$2" "$1"
}

# A note for each number of the list in FILE $2 that is higher than in the older one in FILE $1.
raised() {
  awk 'NR == FNR { if ($0 !~ /^#/ && NF) { was[$1 " " $2] = $3; kind[$2] = 1 } next }
    !/^#/ && NF && kind[$2] && $3 > was[$1 " " $2] + 0 { print "note: " $1 " may have " $3 " of \"" $2 "\", " was[$1 " " $2] + 0 " on origin/main: the commit message says why" }' "$1" "$2"
}

T=$(mktemp -d "${TMPDIR:-/tmp}/check_repeats.XXXXXX"); trap 'rm -rf "$T"' EXIT
case "${1:-}" in
  --self-test)
    cat > "$T/a.rs" <<'X'
fn f() {
    // v["ev"]
    let a = v["ev"].as_f64();
    let b = v.get("ev");
    let c = v.pointer_mut(&format!("/{seat}/ev"));
    out["ev"] = json!(1);
    out["ev"] = v["ev"].clone();
    if x == "cpu" {}
    match x {
        "cpu" => 1,
    }
    const S: [&str; 3] = ["LJ", "HJ", "CO"];
    fn g() -> Result<Vec<u8>, String> {}
    // Result<(), String>
}
#[cfg(test)]
mod tests {
    let a = v["ev"];
    fn h() -> Result<(), String> {}
}
X
    got=$(kinds "$T/a.rs" | sort | uniq -c | awk '{ printf "%s%s ", $2, $1 }')
    [ "$got" = "lookup4 positions1 string-error1 word2 " ] && echo "check-repeats counts: ok" || echo "check-repeats counts: got $got"
    [ "$(kinds "$T/a.rs" | grep -cx string-error)" = 1 ] && echo "check-repeats string-error: ok" || echo "check-repeats string-error: wrong"
    mkdir "$T/src"; printf '// var("THETA_A")\nstd::env::var("THETA_A");\nstd::env::var_os("THETA_A");\nstd::env::var("HOME");\n' > "$T/src/a.rs"
    [ "$(variables "$T/src" | grep -c .)" = 2 ] && echo "check-repeats variables: ok" || echo "check-repeats variables: wrong"
    printf 'a lookup 3\na word 2\na copied 30\nb copied 11\n' > "$T/n"; printf 'a lookup 2\na word 5\na copied 20\n' > "$T/l"
    [ "$(faults "$T/n" "$T/l" | cut -c1-5 | tr '\n' ' ')" = 'a: 3  b: 11 ' ] && [ "$(raised "$T/l" "$T/n" | grep -c .)" = 3 ] && echo "check-repeats compares: ok" || echo "check-repeats compares: wrong"
    node scripts/one-letter.mjs --self-test
    node scripts/lost-codes.mjs --self-test ;;
  --found) counts ;;
  --lower)
    counts > "$T/n" || { echo "check-repeats: the copies or the letters could not be counted (scripts/check-copies.mjs --counts, scripts/one-letter.mjs --counts)" >&2; exit 2; }
    awk 'NR == FNR { now[$1 " " $2] = $3; next } /^#/ || !NF { print; next } { k = $1 " " $2; if (now[k] + 0 < $3) $3 = now[k] + 0; print }' "$T/n" "$LIST" > "$T/l" && cp "$T/l" "$LIST" ;;
  *)
    : > "$T/f"
    counts > "$T/n" || echo "the copies or the letters could not be counted (scripts/check-copies.mjs --counts, scripts/one-letter.mjs --counts; they need node)" > "$T/f"
    { faults "$T/n" "$LIST"; variables crates/*/src; node scripts/lost-codes.mjs; } >> "$T/f"; cat "$T/f"
    git show "origin/main:./$LIST" > "$T/was" 2> /dev/null && raised "$T/was" "$LIST"
    [ ! -s "$T/f" ] ;;
esac
