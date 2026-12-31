#!/bin/bash
# What was cleaned up does not grow back (the owner, 2026-12-30: "as we continue to work, we dont introduce new code quality issues").
#
#   scripts/check-repeats.sh [--self-test | --found | --lower]     (--found: the counts now; --lower: write the smaller ones into the list)
#
# Counts, crate by crate, what should be a field, an enum or one shared list, and compares with scripts/repeats_counts.txt. More than there fails:
#   lookup     a value read by text (`answer["ev"]`, `.get("ev")`): read a struct's field instead
#   word       a choice compared by text (`x == "cpu"`, a match arm `"cpu" =>`): an enum, read once where the text comes in
#   positions  a list of positions written out: ask the one that is there (theta-cards/src/positions.rs, not counted)
#   string-error  an error that is a text (`Result<_, String>`), or made one for a caller that takes no other (`map_err(String::from)`): theta_runtime::error.
#              Counted in every crate. A crate at 0 is converted; with the last one theta-runtime/src/error/bridge.rs goes, and this count.
# And one that is 0 in every crate, tests in src/ too:
#   variable   a THETA_ variable read past the one table (crates/theta-runtime/src/environment.rs): give it a row there
# Fewer is fine: run --lower with the change, so that it stays. A number goes up only with a reason in the commit message. Not counted: tests, tuning
# and the crates whose words are another program's (theta-pio, theta-hrc, theta-history). It counts lines, it doesn't judge them: the reader does.
# Exit 1 with one line per fault. Plain bash 3.2 / awk; no cargo.
set -u
cd "$(dirname "$0")/.." || exit 2
LIST=scripts/repeats_counts.txt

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
    read ~ /[A-Za-z_)?\]]\["[a-z_]+"\]/ || read ~ /\.(get|get_mut|pointer)\("[a-z_\/]+"\)/ { print "lookup" }
    /(==|!=) "[a-z_]+"/ || /^ *(\| )?"[a-z_+0-9-]+"( \| "[^"]+")* =>/ { print "word" }
    /"(LJ|HJ)", *"(HJ|CO)", *"(CO|BTN|BU)"/ { print "positions" }
  ' "$@" /dev/null
}

# "string-error" once for each line of FILE... with one, without tests and comments.
string_errors() {
  awk '
    FNR == 1 { skip = 0; pending = 0 }
    skip { if ($0 ~ /^}/) skip = 0; next }
    /^#\[cfg\((all\()?test/ { pending = 1; next }
    pending && /^#/ { next }
    pending { pending = 0; if ($0 ~ /\{ *$/) skip = 1; next }
    /^ *\/\// { next }
    /Result<.*, String>/ || /map_err\(String::from\)/ { print "string-error" }
  ' "$@" /dev/null
}

counts() {
  for d in crates/*/; do
    c=$(basename "$d")
    [ -d "crates/$c/src" ] || continue
    # (The bridge itself is where they meet.)
    files=$(find "crates/$c/src" -name '*.rs' | grep -v -e '_tests\.rs$' -e '/tests\.rs$' -e '/tests/' -e '/error/bridge\.rs$' | sort)
    string_errors $files | sort | uniq -c | awk -v c="$c" '{ print c, $2, $1 }'
  done
  for d in crates/*/; do
    c=$(basename "$d")
    case $c in theta-pio | theta-hrc | theta-history) continue ;; esac
    [ -d "crates/$c/src" ] || continue
    files=$(find "crates/$c/src" -name '*.rs' | grep -v -e '/tune/' -e '/tune\.rs$' -e '/tuning\.rs$' -e '_tests\.rs$' -e '/tests\.rs$' -e '/reference/' -e '/theta-cards/src/positions\.rs$' | sort)
    [ -n "$files" ] || continue
    # (No path of the repository holds a space.)
    kinds $files | sort | uniq -c | awk -v c="$c" '{ print c, $2, $1 }'
  done
}

# A fault for each line under the folders $@ that reads a THETA_ variable by itself. (The table's own file makes the names.)
variables() {
  grep -rnE '(^|[^_])var(_os)?\( *"THETA_' "$@" --include=*.rs | grep -vE '^[^:]+:[0-9]+: *//' |
    awk -F: '{ print $1 ":" $2 ": reads a THETA_ variable by itself: give it a row in crates/theta-runtime/src/environment.rs (scripts/check-repeats.sh)" }'
}

# Faults of the counts in FILE $1 against the list in FILE $2.
faults() {
  awk 'NR == FNR { if ($0 !~ /^#/ && NF) most[$1 " " $2] = $3; next }
    $3 > most[$1 " " $2] + 0 { print $1 ": " $3 " of \"" $2 "\", " most[$1 " " $2] + 0 " allowed: use a field, an enum or the one list (scripts/check-repeats.sh says which)" }' "$2" "$1"
}

T=$(mktemp -d "${TMPDIR:-/tmp}/check_repeats.XXXXXX"); trap 'rm -rf "$T"' EXIT
case "${1:-}" in
  --self-test)
    cat > "$T/a.rs" <<'X'
fn f() {
    // v["ev"]
    let a = v["ev"].as_f64();
    let b = v.get("ev");
    out["ev"] = json!(1);
    out["ev"] = v["ev"].clone();
    if x == "cpu" {}
    match x {
        "cpu" => 1,
    }
    const S: [&str; 3] = ["LJ", "HJ", "CO"];
    fn g() -> Result<Vec<u8>, String> {}
    // Result<(), String>
    g().map_err(String::from)?;
}
#[cfg(test)]
mod tests {
    let a = v["ev"];
    fn h() -> Result<(), String> {}
}
X
    got=$(kinds "$T/a.rs" | sort | uniq -c | awk '{ printf "%s%s ", $2, $1 }')
    [ "$got" = "lookup3 positions1 word2 " ] && echo "check-repeats counts: ok" || echo "check-repeats counts: got $got"
    [ "$(string_errors "$T/a.rs" | grep -c .)" = 2 ] && echo "check-repeats string-error: ok" || echo "check-repeats string-error: wrong"
    mkdir "$T/src"; printf '// var("THETA_A")\nstd::env::var("THETA_A");\nstd::env::var_os("THETA_A");\nstd::env::var("HOME");\n' > "$T/src/a.rs"
    [ "$(variables "$T/src" | grep -c .)" = 2 ] && echo "check-repeats variables: ok" || echo "check-repeats variables: wrong"
    printf 'a lookup 3\na word 2\n' > "$T/n"; printf 'a lookup 2\na word 5\n' > "$T/l"
    [ "$(faults "$T/n" "$T/l" | grep -c .)" = 1 ] && echo "check-repeats compares: ok" || echo "check-repeats compares: wrong" ;;
  --found) counts ;;
  --lower)
    counts > "$T/n"
    awk 'NR == FNR { now[$1 " " $2] = $3; next } /^#/ || !NF { print; next } { k = $1 " " $2; if (now[k] + 0 < $3) $3 = now[k] + 0; print }' "$T/n" "$LIST" > "$T/l" && cp "$T/l" "$LIST" ;;
  *)
    counts > "$T/n"; { faults "$T/n" "$LIST"; variables crates/*/src; } > "$T/f"; cat "$T/f"; [ ! -s "$T/f" ] ;;
esac
