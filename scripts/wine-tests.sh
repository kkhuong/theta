#!/bin/bash
# The tests that meet Windows (paths, files, processes, the system's texts), on Windows builds under Wine: Linux, no
# Windows machine, no CI (results/windows_kinds_2026-12-24). For merge sessions, before the ci/* push.
#
#   scripts/wine-tests.sh [--all] [nextest options, e.g. -E 'package(theta-update)']
#
#   --all   the whole suite instead of the nextest profile `windows-first` (.config/nextest.toml)
#
# Needs: apt-get install wine64 gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64; rustup target add x86_64-pc-windows-gnu;
# cargo-nextest, unzip. Git and sqlite3 for Windows (the update and VAULT tests start them) are downloaded once from
# their projects into ${THETA_WINE_TOOLS:-~/.cache/theta-wine}, checksums below. Builds in $CARGO_TARGET_DIR (default
# target/): 26 GB for the whole suite's programs.
#
# Shown as on Windows (measured with a probe, Wine 9): `\\?\` paths and `/` behind them (error 123), flushing a file
# opened for reading (5), writing a mapped file (1224), deleting or replacing a file held without sharing (5, 32), a
# missing folder (3), `.exe` in names, `\` in paths.
# Not shown: set_len on an append handle, reads under another handle's lock, `a:b` as a hidden stream, short names
# (RUNNER~1), Git's hooks and Git Bash (their `sh` hangs in every pipe), WARP, the speed of a runner. scripts/check-windows.sh finds the first.
# Fails only here: scripts/wine-tests.known (Wine's own differences, one test a line with the reason).
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd); cd "$ROOT" || exit 2
ALL=0; [ "${1:-}" = --all ] && { ALL=1; shift; }
WINE=; for w in /usr/lib/wine/wine64 "$(command -v wine64)" "$(command -v wine)"; do [ -x "$w" ] && { WINE=$w; break; }; done
[ -n "$WINE" ] || { echo "wine-tests.sh: no Wine (see the top of this file)" >&2; exit 2; }
command -v x86_64-w64-mingw32-gcc > /dev/null || { echo "wine-tests.sh: no MinGW (see the top of this file)" >&2; exit 2; }
TOOLS=${THETA_WINE_TOOLS:-$HOME/.cache/theta-wine}
tool() { # NAME SHA256 URL: unpacked in $TOOLS/NAME
  [ -d "$TOOLS/$1" ] && return 0
  mkdir -p "$TOOLS" && curl -fsSL -o "$TOOLS/$1.zip" "$3" && echo "$2  $TOOLS/$1.zip" | sha256sum -c --quiet \
    && unzip -q -o "$TOOLS/$1.zip" -d "$TOOLS/$1.part" && mv "$TOOLS/$1.part" "$TOOLS/$1"
  local rc=$?; rm -rf "$TOOLS/$1.zip" "$TOOLS/$1.part"
  [ $rc = 0 ] || { echo "wine-tests.sh: cannot get $1 from $3" >&2; exit 2; }
}
tool git-2.47.1 50b04b55425b5c465d076cdb184f63a0cd0f86f6ec8bb4d5860114a713d2c29a \
  https://github.com/git-for-windows/git/releases/download/v2.47.1.windows.1/MinGit-2.47.1-64-bit.zip
tool sqlite-3.47.2 8c7fffbf4eec1f43e63153cca6deb018e4360d4d6b0d99bbdd2a541c53b7fa1c \
  https://www.sqlite.org/2024/sqlite-tools-win-x64-3470200.zip
W=$(mktemp -d "${TMPDIR:-/tmp}/theta-wine.XXXXXX")
export WINEPREFIX="${THETA_WINEPREFIX:-$W/prefix}"; mkdir -p "$WINEPREFIX"
# Wine's server of this prefix, and every program left in it, ends before its folder goes (a clean environment here too).
trap 'env -i HOME="$HOME" PATH=/usr/bin:/bin WINEPREFIX="$WINEPREFIX" wineserver -k 2> /dev/null; rm -rf "$W"' EXIT
trap 'exit 130' INT TERM
# The runner: a clean environment (Ubuntu's Wine 9 aborts on a large one) with what the tests read, and an end for a test that
# hangs in Wine (THETA_WINE_LIMIT seconds, default 600; it then fails with exit code 124).
cat > "$W/run.sh" <<RUN
#!/bin/bash
keep=(); for v in \$(compgen -e | grep -E '^(THETA_|CARGO|NEXTEST|RUST_|GOLDEN|RAYON|LEDGER)'); do keep+=("\$v=\${!v}"); done
exec timeout -k 10 "\${THETA_WINE_LIMIT:-600}" env -i HOME="\$HOME" PATH=/usr/bin:/bin WINEPREFIX="$WINEPREFIX" WINEDEBUG=-all WINEPATH="Z:$TOOLS/git-2.47.1/cmd;Z:$TOOLS/sqlite-3.47.2" "\${keep[@]}" "$WINE" "\$@"
RUN
chmod +x "$W/run.sh"
"$W/run.sh" wineboot -i > /dev/null 2>&1 || { echo "wine-tests.sh: Wine does not start" >&2; exit 2; }
known=$(sed 's/ *#.*//; /^ *$/d; s/.*/test(=&)/' scripts/wine-tests.known | paste -sd'|')
profile=windows-first; crates=(); for c in update ledger runtime library save hrc history cli server api preflop pio; do crates+=(-p "theta-$c"); done
[ $ALL = 0 ] || { profile=fast-test; crates=(--workspace --exclude theta-check); }
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUNNER="$W/run.sh" CARGO_INCREMENTAL=0 CARGO_PROFILE_FAST_TEST_STRIP=symbols THETA_COMPAT="${THETA_COMPAT:-hrc}"
cargo nextest run --profile $profile --cargo-profile fast-test --locked "${crates[@]}" \
  --target x86_64-pc-windows-gnu --no-fail-fast ${known:+-E "not ($known)"} "$@"
