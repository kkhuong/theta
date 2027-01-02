#!/bin/sh
# Ship a release of theta: checks, commit (theta/ only), push the monorepo, push theta/ to the public
# mirror (release.json: mirrorRemote / mirrorUrl), then publish the signed version file (and, until 2027-03-31, the old sealed one).
#
#   scripts/ship.sh < message.txt
#   echo "What changed" | scripts/ship.sh --no-checks
#
# Run only when the owner asks for a release. `theta-release publish` repeats the last step if it failed.
# First, always (--no-checks too): the public CI passed on this very version with everything the nightly has. Some tests run there only
# (x86-64-v3's, Intel macOS, Miri), so a landing's own run is not enough.
set -e
cd "$(dirname "$0")/.."
if [ -n "$(git status --porcelain -- .)" ]; then
  echo "No release: theta/ has changes that no test has seen. Commit and land them first." >&2; exit 1
fi
node scripts/ci-jobs.mjs --release "$(git rev-parse HEAD:./)" || {
  echo "(Where the last run of this script made its version commit and then could not push: push it, theta/ to the mirror too, and run" >&2
  echo " \`cargo run --release -p theta-update --bin theta-release -- publish\`. That commit is no new version to test.)" >&2; exit 1
}
# The release signing key: from the environment (GitHub secret UPDATE_SIGNING_KEY), else the
# releaser's key file. Read into the environment only; never an argument, never printed.
if [ -z "${UPDATE_SIGNING_KEY:-}" ] && [ -r "$HOME/.theta-keys/update-ed25519.key" ]; then
  UPDATE_SIGNING_KEY=$(cat "$HOME/.theta-keys/update-ed25519.key")
  export UPDATE_SIGNING_KEY
fi
exec cargo run --release --quiet -p theta-update --bin theta-release -- ship "$@"
