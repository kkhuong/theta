#!/bin/bash
# Stand-in C compiler / archiver for scripts/cross-check.sh (cargo check only: nothing is linked).
# Answers cc-rs's compiler probe with the host compiler's preprocessor and writes empty outputs for
# everything else (gcc-style `-o FILE`, MSVC-style `/FoFILE` or `-FoFILE`, `ar crs LIB ...`).
for a in "$@"; do
  if [ "$a" = "-E" ]; then exec cc "$@"; fi
  if [ "$a" = "--version" ] || [ "$a" = "-v" ]; then exec cc --version; fi
done
out=""
prev=""
for a in "$@"; do
  case "$a" in
    /Fo*|-Fo*) out="${a:3}" ;;
    /OUT:*|-OUT:*|/out:*|-out:*) out="${a:5}" ;;
  esac
  [ "$prev" = "-o" ] && out="$a"
  prev="$a"
done
# ar: `ar <flags> <archive> <members...>`
if [ -z "$out" ] && [ $# -ge 2 ] && [[ "$1" != -* ]] && [[ "$2" == *.a || "$2" == *.lib ]]; then out="$2"; fi
if [ -n "$out" ]; then : > "$out"; fi
exit 0
