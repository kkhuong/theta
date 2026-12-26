# Auto sizes screen (2026-12-23, branch theta-cloud-autosize-ui-1223)

The front end of `postflop_auto_sizing` (Sims, Postflop, Auto sizes): `web/app/js/autosizing.js` and its model `autosizingmodel.js`.
What it shows and what the operation does not return: docs/USAGE.md, "Auto sizes screen".

## Independent review (2026-12-23)

Reviewed at f8b40f157 by a session that did not write it. The site was run in Chromium with a real run on a river (Ks9s4d2c7h, pot 20,
60 behind, dead money in the pot, no further ante, chip EV). Found and fixed on this branch:

1. **The screen could not load, and an existing test could not pass.** `autosizing.js` and `autosizingmodel.js` were missing from the server's embedded
   files (`ASSETS` in `crates/theta-server/src/http.rs`): a built server has no such file to serve, and
   theta-server's `every_web_file_is_embedded` compares that table with the folder. Both are registered now and the test passes. (The
   review ran the site with `THETA_WEB_DIR`, which reads the folder and hides the gap.)
2. **The menu showed the wrong sizes for a preset.** Any preset without a run lit Theta's own list (or the menu of another preset's
   run). A GTOW preset now shows no sizes until its own run, and a click there starts a custom menu. Sizes
   without a fixed chip (b66, r50 in GTOW menus) vanished, also from a custom menu made from the preset; they get a chip now.
3. Negative shares had a hyphen and could read "-0.0%"; they use the minus sign now, and no minus zero.
4. An element that was never shown.

Checked and right: the request the form builds, the answer's fields against the operation's real output, sizes most aggressive first,
Open solve (it opens the chosen solve on the Sims screen with the same frequencies), light theme only, nothing scrolls sideways.
A size's dropped list holds only the sizes the run measured, so it can be shorter than the menu.

Tests: `auto_sizing_model` 34 checks, all of theta-server passes (Linux, `fast-test`). No GPU code, so no Mac check owed. Merges cleanly with main and with
`theta-zero-reach-cubecl-fix`.
