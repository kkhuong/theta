#!/bin/bash
# The desktop app's lock file (crates/theta-desktop/Cargo.lock, a workspace of its own) names what the app needs today: a crate added to
# theta-api and not to it fails the app's build, which is made with --locked and not in every CI run.
#
#   scripts/check-desktop-lock.sh                 (scripts/check-arch.sh runs it)
#
# Prints one line and exits 1 where the file is out of date. Where cargo cannot say (no cargo; packages that are not here and no network) it says
# so on stderr ("note: ..") and exits 0. Builds nothing.
set -u
cd "$(dirname "$0")/.." || exit 2
APP=crates/theta-desktop
command -v cargo > /dev/null || { echo "note: $APP/Cargo.lock not checked: no cargo" >&2; exit 0; }
# Without network first; then with it, for packages this machine does not have.
for offline in true false; do
  said=$(CARGO_NET_OFFLINE=$offline CARGO_NET_RETRY=1 CARGO_TERM_COLOR=never cargo metadata --locked --format-version 1 --manifest-path "$APP/Cargo.toml" 2>&1 > /dev/null) && exit 0
  # (cargo: "the lock file .. needs to be updated but --locked was passed", since 1.8x "cannot update the lock file .. because --locked was passed".)
  if printf '%s\n' "$said" | grep -q -e '--locked was passed'; then
    echo "$APP/Cargo.lock is out of date: cargo metadata --manifest-path $APP/Cargo.toml writes it anew; commit it"
    exit 1
  fi
done
echo "note: $APP/Cargo.lock not checked: $(printf '%s\n' "$said" | grep -m1 '^error' || echo 'cargo metadata failed')" >&2
exit 0
