#!/bin/sh
# Signs a release line for the public version file with the Ed25519 release key.
#
#   UPDATE_SIGNING_KEY=... scripts/sign-release.sh VERSION [TITLE]
#
# The key (64 hex digits) comes only from the environment: in GitHub Actions the secret
# UPDATE_SIGNING_KEY, on the releaser's Mac ~/.theta-keys/update-ed25519.key (scripts/ship.sh
# loads it). Never pass it as an argument, never commit it.
set -e
cd "$(dirname "$0")/.."
if [ -z "${UPDATE_SIGNING_KEY:-}" ]; then
  echo "UPDATE_SIGNING_KEY is not set" >&2
  exit 1
fi
exec cargo run --release --quiet -p theta-update --bin theta-release -- seal "$@"
