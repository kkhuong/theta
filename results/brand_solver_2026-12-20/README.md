# Theta Solver brand, 2026-12-20

Decided 2026-12-20: the in-app logo reads **Theta Solver** now; the Theta Poker assets stay so the app can switch back.
The switch is `BRAND` in `crates/theta-server/web/app/js/brand.js` (`docs/design/brand/tools/switch.sh poker|solver`);
`docs/design/brand/README.md` lists what follows it.

Screenshots: `node shot.mjs http://127.0.0.1:PORT OUT PREFIX` (Chrome headless over the DevTools protocol, device
scale 2) at 1280x720 and 390x844: the Sims home (top bar), About (⋯ › About theta) and Play's new-match title.

- `before_*`: main at bde18ea (Theta Poker), served by a theta-website build with `THETA_WEB_DIR` on main's `web/`.
- `after_*`: this branch (Theta Solver), `THETA_WEB_DIR` on the branch's `web/`.
- `switch_back_poker_about_1280x720.png`: the branch with `switch.sh poker`, then switched back to `solver`.

On phones (390 wide) the top bar shows the bird only (unchanged rule since 2026-12-19); About shows the full wordmark
at every width. Play's title keeps the bird alone (no product word), the same for both brands.

The new wordmarks: `docs/design/brand/theta-solver-two-line.svg` / `-one-line.svg` and `png/theta-solver-*`. The
Theta Poker wordmark SVGs and PNGs rebuilt byte-identical from the generalised `make_brand.py`; the icon PNG, ICO and
ICNS files too (only the bird-only SVGs' title text changed, "Theta Poker" to "Theta").
