#!/bin/sh
# Ship a release of theta: checks, commit (theta/ only), push the monorepo, push theta/ to the public
# mirror (release.json: mirrorRemote / mirrorUrl), then publish the sealed version file.
#
#   scripts/ship.sh < message.txt
#   echo "What changed" | scripts/ship.sh --no-checks
#
# Run only when the owner asks for a release. `theta-release publish` repeats the last step if it failed.
set -e
cd "$(dirname "$0")/.."
exec cargo run --release --quiet -p theta-update --bin theta-release -- ship "$@"
