#!/bin/bash
# switch.sh [solver|poker]   the product brand the app shows (docs/design/brand/README.md, "Switching the brand").
#
# The one switch is `export const BRAND = '...'` in crates/theta-server/web/app/js/brand.js. With an argument this sets
# that line; either way it then makes the desktop app's file-type names in crates/theta-desktop/tauri.conf.json name
# the same brand ("Theta Solver sim", "(Theta Solver opens it)"). theta-server's test tests/brand.rs fails when the two
# disagree. Program names, the window title and <title> stay "theta" whatever the brand.
set -euo pipefail
THETA="$(cd "$(dirname "$0")/../../../.." && pwd)"
JS="$THETA/crates/theta-server/web/app/js/brand.js"
CONF="$THETA/crates/theta-desktop/tauri.conf.json"
if [ $# -ge 1 ]; then
  case "$1" in solver|poker) ;; *) echo "switch.sh: brand is solver or poker" >&2; exit 1 ;; esac
  sed -i '' "s/^export const BRAND = '[a-z]*';/export const BRAND = '$1';/" "$JS"
fi
brand=$(sed -n "s/^export const BRAND = '\([a-z]*\)';/\1/p" "$JS")
case "$brand" in solver) name='Theta Solver' ;; poker) name='Theta Poker' ;; *) echo "switch.sh: no BRAND in $JS" >&2; exit 1 ;; esac
sed -i '' -E "s/Theta (Solver|Poker)/$name/g" "$CONF"
echo "brand: $name (brand.js BRAND = '$brand'; tauri.conf.json file types follow). Rebuild theta-website / theta-desktop to ship it."
