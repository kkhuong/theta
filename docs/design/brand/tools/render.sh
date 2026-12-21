#!/bin/bash
# render.sh SRC.svg W H OUT.png  -- rasterize an SVG at W x H CSS px (scale 1), transparent background
set -e
SRC="$1"; W="$2"; H="$3"; OUT="$4"
D="$(cd "$(dirname "$0")" && pwd)"
PAGE="$D/tmp_render_$$.html"
printf '<!doctype html><html><head><style>html,body{margin:0;padding:0;background:transparent;overflow:hidden}img{display:block;width:%spx;height:%spx}</style></head><body><img src="file://%s"></body></html>' "$W" "$H" "$(cd "$(dirname "$SRC")" && pwd)/$(basename "$SRC")" > "$PAGE"
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --disable-gpu --hide-scrollbars \
  --user-data-dir="$D/chrome-prof-$$" --default-background-color=00000000 --force-device-scale-factor=1 \
  --allow-file-access-from-files --window-size="$W,$H" --screenshot="$OUT" "file://$PAGE" >/dev/null 2>&1
rm -rf "$PAGE" "$D/chrome-prof-$$"; test -s "$OUT"
