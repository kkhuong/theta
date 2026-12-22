#!/usr/bin/env bash
# Theta's GTO Wizard match suite (scripts/gtow_suite.js; docs/USAGE.md section 11, docs/agents.md section 9): run
# before a release.   scripts/gtow_suite.sh --theta target/release/theta [--tier quick|standard|full] [--out DIR]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
exec node "$here/gtow_suite.js" "$@"
