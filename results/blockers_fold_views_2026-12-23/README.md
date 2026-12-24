# Blockers tab and Fold view (2026-12-23, branch theta-cloud-study-ui-1223)

Both views run in the browser on data the server already returned: `web/app/js/blockersmodel.js` and `foldmodel.js` (no DOM),
drawn by `study.js` and `simspost.js`. What each shows: docs/USAGE.md, "Blockers" and "Fold".

## Independent review (2026-12-23)

Reviewed at 33786c322 by a session that did not write it. The site was run in Chromium on a solved turn (Ks9s4d2c, pot 20, 60 behind,
dead money in the pot, no further ante, chip EV; BTN facing b75). Found and fixed on this branch:

1. **"EQR (call)" was the EQR of the whole decision**, on a pot that leaves out the bet, beside an "EQR needed" on the pot with the
   call in it: the two could not be compared. It is now the call's own EQR on that same pot, `(gain + call) / (EQ x (pot + call))`, so
   the two are equal exactly where Call - Fold is 0 (tested). Example: 98s, EQ 46.4 %, needs 64.6 %, realises 76.9 %, gains 2.86bb.
2. **Pot odds and EQR needed under ICM** ignored the risk premium. Under ICM both, and EQR (call), are left blank.
3. **The "By hand class" table was wider than its panel**: its right-hand columns were cut off (Call - Fold among them) and the page
   scrolled sideways. It now fits: one decimal, the combos in small type beside the name, the fold share in the tooltip.
4. Blockers: the colour key said "less often / more often" for EV too; table headings did not line up with their numbers; changes that
   round to zero read "+0" and "-0".
5. An unused variable.

Checked and right: the card index and combo index against the server's order, the class map, removal shares, the ranking's direction,
the parts adding up to Call - Fold (largest gap 0.000bb on the solve), light theme only, no range scrolls.

Tests: `study_views_model` 71 checks, all of theta-server passes (Linux, `fast-test`). Web code only, so no Mac check owed. Merges cleanly with main and with
`theta-zero-reach-cubecl-fix`.
