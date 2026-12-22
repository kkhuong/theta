#!/bin/sh
# Ship a release of theta: checks, commit (theta/ only), push the monorepo, push theta/ to the public
# mirror (release.json: mirrorRemote / mirrorUrl), then publish the signed version file (and, until 2027-03-31, the old sealed one).
#
#   scripts/ship.sh < message.txt
#   echo "What changed" | scripts/ship.sh --no-checks
#
# Run only when the owner asks for a release. `theta-release publish` repeats the last step if it failed.
set -e
cd "$(dirname "$0")/.."
# The release signing key: from the environment (GitHub secret UPDATE_SIGNING_KEY), else the
# releaser's key file. Read into the environment only; never an argument, never printed.
if [ -z "${UPDATE_SIGNING_KEY:-}" ] && [ -r "$HOME/.theta-keys/update-ed25519.key" ]; then
  UPDATE_SIGNING_KEY=$(cat "$HOME/.theta-keys/update-ed25519.key")
  export UPDATE_SIGNING_KEY
fi
exec cargo run --release --quiet -p theta-update --bin theta-release -- ship "$@"
