# Theta brand

**Theta Solver** is the product name now (Kevin, 2026-12-20): the app and its website. The **Theta Poker** wordmarks
are kept beside it so the app can switch back with one line (below). The engine stays **theta**. Program names, the
desktop app's name, its window title and the page `<title>` stay `theta` (`programs.toml`), as Kevin decided on
2026-12-18, whatever the brand.

The mark is a bird whose body is a θ (B4 from the 2026-12-18 logo rounds): a blue θ body with a white bar, a white
eye, and a navy beak and forked tail. The bird has no words, so one set of icons serves both brands; only the
wordmarks differ.

## Switching the brand

The one switch is line 8 of `crates/theta-server/web/app/js/brand.js`:

    export const BRAND = 'solver';   // or 'poker'

`docs/design/brand/tools/switch.sh poker` (or `solver`) sets that line and brings the desktop app's file-type names
in step; after a hand edit, `switch.sh` with no argument does the second part (theta-server's `tests/brand.rs` fails
while they disagree). Then rebuild theta-website and theta-desktop. What follows the switch:

- the top bar's wordmark (bird + "Theta Solver") and its `aria-label` (`js/main.js`);
- About's product line, the same wordmark (`js/about.js`);
- the file types in `crates/theta-desktop/tauri.conf.json`: "Theta Solver sim", "HRC hand (Theta Solver opens it)",
  "PioSOLVER tree (Theta Solver opens it)".

Not following it: the bird (Play's new-match title, the icons), the window title, `<title>`, program names, and the
Sims folder `~/Documents/Theta Poker/Sims` (a data folder: renaming it would strand saved sims).

## Files

The bird-only files keep their `theta-poker-` names (the app and the desktop bundle copy them by name); they carry
no product word, and their SVG title is just "Theta".

| File | Use |
|---|---|
| `theta-solver-two-line.svg` | Main wordmark: the bird, then "Theta" over "SOLVER" spread to the width of "Theta". Splash screens, the website, documents. |
| `theta-solver-one-line.svg` | Bird + "Theta Solver" on one line. Small and tight places: the app's top bar, anywhere "Theta" would be under ~24px tall. |
| `theta-poker-two-line.svg`, `theta-poker-one-line.svg` | The same two forms reading "Theta POKER" / "Theta Poker", kept for switching back. |
| `theta-poker-mark.svg` | The bird alone, tight box. |
| `theta-poker-icon.svg` | The bird centred in a square, transparent: icons 48px and up. |
| `theta-poker-icon-small.svg` | The same with a thicker θ bar and a bigger eye, for 16 to 32px (browser tab). The GUI's `favicon.svg`. |
| `theta-poker-app-icon.svg` | App icon: the bird on a light tile, macOS layout (1024 canvas, 824 tile, shadow). |
| `theta-poker.icns` | macOS app icon, 16 to 1024px (`crates/theta-desktop/icons/icon.icns`). |
| `favicon.ico` | 16, 24, 32 (small drawing), 48, 64, 256: the GUI's `favicon.ico` and the Windows app icon (`icons/icon.ico`). |
| `png/` | PNG exports: app icon 512 and 1024, icon 180 (touch icon) and 512, the four wordmarks (two per brand) at 1x and 2x. |
| `tools/` | The generator. `tools/build.sh` rebuilds every file here from `tools/make_brand.py`; `tools/switch.sh` switches the app's brand. |

## Rules

- Colours: navy `#00175A` (text, beak, tail), blue `#006FCF` (θ body), white (θ bar, eye).
- "Theta" is Helvetica Neue Bold with -0.02em tracking; "SOLVER" (or "POKER") is semibold capitals at 0.42 of its
  size, spread so its ink runs exactly under "Theta"; "Solver" (or "Poker") in the one-line form is regular.
- Under about 12px for the capitals line, use the one-line form or the icon alone: the spread capitals stop being readable.
- Up to 32px use the small icon drawing.
- The SVG wordmarks hold live text (Helvetica Neue, then Helvetica, Arial). On machines without Helvetica Neue the letters
  come from the fallback font; the PNGs were rendered on macOS. Convert the text to outlines once a final typeface
  with a licence that allows it is chosen.

## Rebuild

    docs/design/brand/tools/build.sh            # needs Google Chrome (headless renders), snake, iconutil (macOS)

`tools/measure.html` measured the glyph widths (`tools/measure.json`) in Chrome on macOS; re-run it in headless Chrome
(`--dump-dom`) if the typeface changes. After a rebuild, copy the app's copies: `theta-poker.icns` to
`crates/theta-desktop/icons/icon.icns`, `png/theta-poker-app-icon-512.png` to `icons/icon.png`, `favicon.ico` to
`icons/icon.ico` and `crates/theta-server/web/favicon.ico`, `theta-poker-icon-small.svg` to
`crates/theta-server/web/favicon.svg`.
