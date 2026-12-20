#!/bin/bash
# build.sh DEST : every Theta brand file (the shared bird icons, the Theta Solver and Theta Poker wordmarks) into DEST
# (docs/design/brand of a theta checkout)
set -e
D="$(cd "$(dirname "$0")" && pwd)"; DEST="${1:-$D/..}"; R="$D/render.sh"; O="$D/out"
snake -I "$D/make_brand.py" "$O" >/dev/null
mkdir -p "$DEST/png" "$D/ico" "$D/theta-poker.iconset"
cp "$O"/*.svg "$DEST/"
# PNGs
"$R" "$O/theta-poker-app-icon.svg" 1024 1024 "$DEST/png/theta-poker-app-icon-1024.png"
"$R" "$O/theta-poker-app-icon.svg" 512 512 "$DEST/png/theta-poker-app-icon-512.png"
"$R" "$O/theta-poker-icon.svg" 512 512 "$DEST/png/theta-poker-icon-512.png"
"$R" "$O/theta-poker-icon.svg" 180 180 "$DEST/png/theta-poker-icon-180.png"
# wordmarks of each brand (one-line widths: make_brand.py prints them)
for b in solver:368:736 poker:358:716; do
  IFS=: read -r n w1 w2 <<< "$b"
  "$R" "$O/theta-$n-two-line.svg" 487 144 "$DEST/png/theta-$n-two-line.png"
  "$R" "$O/theta-$n-two-line.svg" 974 287 "$DEST/png/theta-$n-two-line@2x.png"
  "$R" "$O/theta-$n-one-line.svg" "$w1" 52 "$DEST/png/theta-$n-one-line.png"
  "$R" "$O/theta-$n-one-line.svg" "$w2" 104 "$DEST/png/theta-$n-one-line@2x.png"
done
# favicon / Windows icon: the tuned drawing up to 32px, the regular one above
for s in 16 24 32; do "$R" "$O/theta-poker-icon-small.svg" $s $s "$D/ico/$s.png"; done
for s in 48 64 256; do "$R" "$O/theta-poker-icon.svg" $s $s "$D/ico/$s.png"; done
snake -I "$D/pack_ico.py" "$DEST/favicon.ico" "$D"/ico/{16,24,32,48,64,256}.png
# macOS app icon
I="$D/theta-poker.iconset"
for s in 16 32 128 256 512; do
  "$R" "$O/theta-poker-app-icon.svg" $s $s "$I/icon_${s}x${s}.png"
  "$R" "$O/theta-poker-app-icon.svg" $((s*2)) $((s*2)) "$I/icon_${s}x${s}@2x.png"
done
iconutil -c icns "$I" -o "$DEST/theta-poker.icns"
echo done
