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

## Preflop, ICM and the tournament setup (branch theta-sims-preflop)

Built on the foundation by moving the existing preflop pieces into it, not rewriting them:

- **Preflop on the Sims screen** (`js/simspre.js`, model `js/simspremodel.js`): an adapter over the preflop solver's
  views (`solve.js` view and prefixes, `handdata.js` actionsOf / lineOf / rangesAlong, `hand.js` handTree,
  describeEntry), so every engine (push/fold, full trees, opened .theta / .hrcz / .hrcv files) and every node command
  keeps working. Panels: Hand (the foundation's, CSTE under ICM), Table (the old Table section restyled: what each
  seat did on the line, blinds posted, stacks behind, the pot), ICM pressure (the Tools page's bubble factors and risk
  premiums, `bubble.js` compute, as the board's heat matrix with the actor's row outlined) and cEV vs ICM (the old
  "Compared with chip EV" section: solve.js startCompare / view 'compare'). The spot card's **cEV | ICM | Both**
  switch: cEV puts the chip EV solve on the whole screen, Both adds the cEV vs ICM panel. Lock / Tree on the current
  card open the full browser (the old three panes, kept as they were: locks, node menu, best response, quiz, the
  tree, models, run options, exports) at that decision; its "Sims screen" button comes back. A line that reaches the
  flop ends in a FLOP card with "Study the flop" (the old "Flop after … →" handoff).
- **Tournament setup** (`js/simstourney.js`): the Quick MTT form split into its pieces (`tourneyform.js` quickParts;
  quickForm lays the same pieces out in the old left pane) and laid out as the Tournament board: the navy band, the
  Tournament card with − / + and the stage buttons, Payouts with the ladder chart and bands, This table with the
  blinds in one field and each seat's player, live ICM equity (`icm`), the bar with Solve (the page's own solve bar:
  progress, Stop, the memory line). New model code in `tourney.js` (no DOM): blindsText / parseBlinds (100/200(200),
  100(25)/200(25), 100/200, 2M/4M(4M)), stages, prizeAt, nextJump, payoutBands, the players-left slider; the GTOW
  spot files' player names fill the seats.
- Foundation change (additive, one line): the spot card takes `tagEl`, a node in place of the tag (the switch).

Data in the screenshots: the GTOW fixture `fixtures/gtow/icm/a1_ft_8.json` (2025 WSOP Paradise $25K Super Main final
table, 8 left of 2,891, 436 paid, blinds 2M/4M(4M) BB ante from the stack, blind first), solved by theta in the Quick
MTT form (ICM over the final table, push or fold, 300 iterations). The risk premiums and bubble factors equal the
board's (theta's ICM on both); the strategies are theta's push/fold solve, not GTO Wizard's raise tree.

| | 1440x900 | 1280x720 | 390x844 |
|---|---|---|---|
| Tournament setup | app_tournament / design_tournament | app_tournament / design_tournament | app_tournament / design_tournament |
| ICM final table, BTN to act | app_preflop_icm_btn / design_studyicm | app_preflop_icm_btn / design_studyicm | app_preflop_icm_btn, app_preflop_icm_pressure / design_studyicm |
| First decision | app_preflop_icm_root | | |
| cEV vs ICM (Both) | app_preflop_both | | |
| Preflop body, cEV board | design_study_preflop | | |

Tests: node test `crates/theta-server/tests/sims_preflop.rs` (68 checks: labels, the class order, CSTE, the node, the
end of a line, the strip, the pressure matrix, the blinds field both ways, stages, pay jumps, bands, the slider);
jsdom smoke page `simspre` (42 checks: the setup, every form edit keeping the other inputs, live ICM, Solve to the
Sims screen, the strip, the panels, the line by clicks and keys, BB wins, Both, cEV, Lock, Change); `home` updated
(Tournament spot opens the tournament setup); the older preflop pages keep the three panes (`preflop.view`
'classic') and pass: preflop, tourney, w1-pushfold, w3-mtt, w3-tournament, w3-structures, cash, w3-cash, w7-stale,
w5-shell. No console errors in the Chrome runs.

Differences from the canvas, and why:
- The strategies are theta's push/fold solve of the Quick MTT form (All-in / Fold); the boards show GTO Wizard's raise
  tree (Raise 2bb). A raise tree is the Tournament form's (full tree, Monte Carlo); its decisions show the same way.
- Grid views are the foundation's EV, Equity, EQR, Strategy (the boards: EV, Strategy); EQR stays empty preflop
  unless Settings > Advanced turns theta's preflop EQR on (GTO Wizard has none).
- The head shows the pot and every stack behind; the range CSTE ("CSTE 0.34bb") is not in the foundation's head.
- U8–CO's folds are one card per seat (the StudyIcm board's way), not the cEV board's grouped U8–CO card.
- Stacks are written with two decimals (41.25bb, the foundation's bb()); the boards round to one (41.3bb).
- No "Close: folding is better by only 0.006bb" line in the Hand panel (no explaining prose in panels).
- The tournament setup keeps the app's top bar on phones (the board has its own bar with ‹ and Change), the number
  fields show plain digits (2891, not 2,891: they are number inputs with the numeric keypad), there is no Steepness
  slider (disabled on the board) and no "Save as preset" (the Tournaments list of the home keeps each tournament).
- Live ICM covers final tables and fields of up to 20 with every stack listed (the `icm` operation's limit); a bigger
  MTT field says its equities come with the solve.
