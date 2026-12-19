# Sims redesign in the app (2026-12-19)

The Sims screens built into the app from the design Kevin approved on the design canvas (boards Home, Study,
StudyIcm, Main, Runouts, EquityBoth, Tournament, the phone / tablet / laptop boards; notes "principles", "devices",
"data"), in the app's own plain JS/CSS, in stages, each merged on its own.

Screenshots: `app_*` are the app (headless Chrome against a fast-test `theta-website` with a scratch root);
`design_*` are the canvas boards rendered at the same size by a small dc runtime (sc-if, sc-for, {{ }} bindings,
dc-import, renderVals(); the boards' data files mapped to their blobs). No console errors in any run.

## Stage 1: the Sims home and the navigation

- Top bar (`js/main.js`): the four sections of the design, **Sims** (the home, Preflop, Postflop), **Play**,
  **Review** (My hands, Import) and **Tools** (Tools, Range editor, Models, Files); the current section underlined
  in navy. Beside them the breadcrumb (`setCrumbs`): Sims › Preflop › the spot's name, Sims › Postflop › Ks7d2c;
  a section of several pages shows its pages there as tabs (`app_tools_tabs_1440x900.png`). Settings is a link on
  the right as on the boards; ? and ⋯ stay. Every page key (P F R G M O K D I) still works.
- Sims home (`js/home.js`, `js/simsstore.js`): Tournament spot (the Quick MTT form), Postflop spot, Cash game (the
  cash form), Open a file (the system's Open panel, ⌘O, in the desktop app; the Files page in a browser); Continue
  (the last preflop and postflop spots, then the recent files: the desktop app's Open Recent list with the Sims
  folder's autosaves, or this browser's; × removes a file from the list); Tournaments (each tournament solved in the
  Quick MTT form, by name: entries, places paid, the stages saved; a click opens its last form, Add a new one,
  × drops it).

| | 1440x900 | 1280x720 | 390x844 |
|---|---|---|---|
| Sims home | app_home / design_home | app_home / design_home | app_home / design_home |

Tests: jsdom smoke page `home` (25 checks: the sections, the start cards, Tournament spot opening the Quick MTT form
with the breadcrumb, a tournament noted twice is one row with two stages, its click opens its form, × drops it, the
Tools and Review tabs) and `w5-shell` (the start cards); all 32 smoke pages pass.

Differences from the canvas, and why:
- Continue's rows are the app's real recent files (the file's name, its kind and format, "Saved · 21:40"), not the
  canvas's written titles ("Super Main final table · BTN to act"): the recent-files list keeps a path, a kind and a
  format, not the spot's description. The last preflop and postflop spots come first.
- The Tournaments list holds what was solved in the Quick MTT form on this machine (there is no tournament library
  in theta); "from your hands" tournaments (My hands) are not listed.
- "Open a file" says theta, HRC, PioSOLVER: a hand history is opened by Import, not by Open.
- The site header keeps the app's 44px bar (the boards' 64px header with a 18px logo): the grid screens need the
  height.

## The Sims screen foundation (shared by every Sims page)

`js/simsmodel.js` (the model, no DOM; node test `crates/theta-server/tests/sims_model.rs`, 51 checks) and
`js/simscreen.js` (`createSimScreen(adapter)`: the layout, the decision strip, the square grid, the Hand panel and
the panel shell); their interfaces are in docs/GUI.md, "Sims screen foundation". Pages give an adapter and panels
and do not change the two modules.

`foundation_*` show the foundation driven by the postflop adapter of the next stage (a turn spot Ks7d2c4h, 8.54bb
pot, 36.48bb behind, BTN vs BB, b20 / b55 on the turn), against `design_study_*`: the strip (‹ Sims, the spot card,
TURN, BB b20 56.4% chosen, BTN facing it current with r55 / Call / Fold, the dashed next card), the grid capped by
the window (whole and square at 1280x720), Runout hotness (every river card), Equity (both curves, EV / EQ / EQR /
combos), Hand (mix, Action / Frequency / EV, EV / EQ / EQR, each combo); phone: compact strip, tabs, action bar.
