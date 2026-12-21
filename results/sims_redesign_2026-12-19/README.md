# Sims redesign in the app (2026-12-19)

The Sims screens built into the app from the design the owner approved on the design canvas (boards Home, Study,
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

## Stage 2: the postflop page on the Sims screen

`js/simspost.js` (the postflop adapter and panels) and `js/postflop.js` (a solve, an opened file or the last solve
open the Sims screen; Change goes back to the setup, "Sims screen" comes back; Lock opens the full browser at the
node). The form gained the players' positions (BB / BTN by default; a preflop line's seats).

| | 1440x900 | 1280x720 | 390x844 |
|---|---|---|---|
| Turn spot, BB first | app_postflop_turn_root | | |
| BTN facing b20 | app_postflop_facing (design_study_1440x900) | app_postflop_facing (design_study_1280x720) | app_postflop_facing (design_study_390x844) |

The grid is whole and square at every size (1280x720: 412px, under the 44px bar and the strip). Spot: Ks7d2c4h,
pot 8.54bb, 36.48bb behind, BB (OOP) vs BTN (IP), turn b20 / b55, river b75 or all-in, 120 iterations at 1.5% of the
pot (fast-test build, 4 threads) — a turn spot because the flop tree of the design's spot needed 1.2GB with 2.7GB
free on the shared machine. Console: only the setup's memory probe (postflop_solve with a tiny memory_mb, answered
400 on purpose, as before).

Tests: jsdom smoke page `sims` (40 checks: a solve opens the screen; strip, spot card, street card, current card in
order with frequencies and bNN; head; the views, Range height, Horizontal, remembered; phone layout; Hand, Equity,
Insights panels; playing from the strip, Backspace, →, a past card's other action, key 1; Change, Sims screen,
Lock; a turn spot with SB out of position: Runout hotness over every river card, the river card picker). The
`postflop` page keeps testing the full browser (`postflop.simView` false).

Differences from the canvas, and why:
- The strip starts at the postflop spot's street: a postflop solve has no preflop line (the canvas's U8–CO, BTN, SB,
  BB cards come from a preflop solve; that is the preflop page's strip).
- Runout hotness colours by either player's EV or the first player's bets (the canvas's "BB leads"); "Your hand" is
  not there: postflop_turn_cards has no per-hand numbers. On the flop the other player's EV is the pot minus the
  first player's (chip EV without rake). On the turn the river cards are read one node at a time (no river report in
  the API). "Full report" opens the existing Turn cards dialog until the turn report screen lands.
- Equity: cEV only on this page; the cEV | ICM | Both switch of EquityBoth needs ICM's chip-EV pair per node (the
  ICM page's work). No marker on the curves unless hovered (our rule), so the selected hand is not dotted.
- Insights: "Colour the grid by reason" is not there yet; postflop_why runs with aside false (no extra solve), and
  a size taken under 5% is marked `*` (its split is rough) instead of solving it aside.
- Lock opens the full browser at the node (its lock panel, best response, quiz, exports) instead of a lock sheet on
  the Sims screen.

## Stage 3: preflop, ICM and the tournament setup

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

## Stage 4: the reports (flop, turn, river)

`js/simsreport.js` (the page and its data) and `js/simsreportmodel.js` (no DOM; node test
`crates/theta-server/tests/sims_report_model.rs`, 66 checks on saved data in `crates/theta-server/tests/data/sims_report`),
built on the foundation (one addition: `screen.overlay(el, { street })`, the report under the strip, the street card
marked open). The existing report code is reused, not rewritten: report.js's settings and arguments
(`reportPrefs` / `reportArgs`, the settle check kept on), report_queue for running, the report dialog as Settings…
(accuracy, sizes, Insights, best size, compare, CSV), postflop_turn_cards for the turn, postflop_node for the river,
postflop_report_save / _load for the file (`turn` / `river` hold the turn and river reports).

Data in the screenshots: `app_report_flop_*`, `turn_*`, `river_*` open a report file made from theta's own numbers
(`results/gui_merge_2026-12-16/smoke/data/sims_report.json`): the six-flop report of
`results/settled_root_2026-12-18` (report_auto: GTO Wizard library spot MTTGeneral, 8-max, 40.125bb, **ante 0.125bb
from every player, from the stack**, BTN opens 2.3bb, BB calls; pot 6.1bb, 37.7bb behind; settle check on; Th9h6c
stopped unsettled at the 3000-iteration cap) and the K72 turn and river reads of
`results/k72_turn_river_reports_2026-12-18` (theta's solve at 0.37% of the pot, run without the settle check: "Not
checked"), chips converted to bb (1bb = 100). `app_report_live_*` are a small solve in the app (Ks7d2c, pot 6.1bb,
37.7bb behind, BB vs BTN, flop b33, turn and river b75 / all-in, 150 iterations, 4 threads): the FLOP card's report
before any flop report is run, and the river report reached from the tree (Flop and Turn steps above it). No report
solve was run for this stage (the machine's load stayed at 25-30). Console: only the setup's memory probe (400 on
purpose, as before).

| | app | canvas |
|---|---|---|
| Flop report, BB first / BTN after the check | app_report_flop_bb_1440x900, app_report_flop_btn_1440x900 | design_StudyReport_1440x1000 |
| Flop report, Textures | app_report_flop_textures_1440x900 | (the board's Textures tab) |
| Turn report, BTN after the check | app_report_turn_btn_1440x900 | design_TurnReport_1440x1500 |
| River report, BTN after the check | app_report_river_btn_1440x1200 | design_RiverReport_1440x1200 |
| Laptop / tablet / phone | app_report_turn_bb_1280x720, app_report_turn_bb_834x1194, app_report_flop_bb_390x844, app_report_turn_bb_scrolled_390x844, app_report_live_river_bb_390x844 | |

Numbers check against the sources: BB checks Ks7d2c at 86.7% frequency (settled_root's table), BTN checks 46% over the
49 turn cards after the check (k72 README: 46.3%), BB checks the river 98.6% (k72: 98.6%).

Tests: model `sims_report_model.rs` (card groups equal postflop_turn_cards's on all 49 turns of Ks7d2c, river cards on
a four-card board, textures, bNN / rNN / All-in labels and colours, the six-flop doc, EVs adding up to the pot, EQR,
averages, filters, sorting, columns, groups); jsdom smoke page `sims-reports` (50 checks: a solve's FLOP / TURN /
RIVER Report, toggling, a row to its card, Esc; the file: columns, Unsettled marks, EV / EQ / EQR, three sorts, the
rank picker, Pairing, Connectivity, Textures, the tree to the turn and river reports, the steps back, Close);
`report` now opens the dialog from the page's Settings… and checks the page shows the finished report; `sims`,
`postflop`, `w5-files`, `home`, `w5-shell` pass unchanged.

Differences from the canvas, and why:
- EV is GTO Wizard's pot-share EV at the street (the solve's root-relative EV plus the chips each put in before the
  street), so both players' EVs add up to the pot; the canvas's turn and river EVs were the root-relative ones (1.2bb
  lower on the turn of K72). EQR = EV / (EQ x pot) on the same EV (equals postflop_node's `values.eqr`).
- The rank picker is a select per slot (the system's picker on phones) instead of click-to-cycle through 13 ranks.
- Unsettled: a `!` mark on the flop with amber numbers, the averages that include it amber too, and "N unsettled" in
  the title; a turn or river report shows its solve's verdict (Unsettled, or Not checked: the Sims solves run without
  the settled-root check, which tracks only the flop's first decisions).
- A report file whose flops do not include the solved spot opens on its own page (no strip: there is no line to
  show); with the solved flop it opens under the strip as on the canvas.
- A flop row opens that flop: the solved one on the Sims screen, another in the setup with that board (the canvas
  linked only K72). IP's bet in the tree goes to the next street's report on the solved flop / the line's turn card,
  or to a report the file keeps; other bets are dimmed.
- No "In short" or Insights tables on the page (no explaining prose); they stay in the dialog behind Settings….

## Stage 5: the phone / tablet pass (every Sims page)

At 390x844 (phone, mobile emulation) and 834x1194 (tablet, touch emulation: `pointer: coarse`) over the Sims home,
the tournament setup, preflop / ICM, postflop and the reports, against the canvas's PhoneHome, PhoneTournament,
PhoneHandStudy, TabletSims and TabletTournament boards (`design_phone*`, `design_tablet*`; LaptopSims is the 1280x720
check of the earlier stages). One CSS section ("Phones and tablets", end of `app.css`); no page's script changed.

Audit (`phone_audit.js` in every page state, before -> after): no page scrolls sideways at either size, before or
after (only the strip scrolls, inside itself). Controls under 44px on phones: home 5 -> 2 (the logo; Play is 42px
wide in the 44px nav), tournament setup 36 -> 4 (the logo, Play, two checkboxes, each now in a 44px row), preflop 16
-> 9, postflop 15 -> 8, flop report 17 -> 8; what is left on the Sims screens is the strip: its rows (tools 28px,
the current card's actions 26px: the bottom bar repeats them at 52px) and the spot card's cEV | ICM | Both (30px).
Tablet with touch: home 1 (the logo), tournament setup 4 (logo, the players-left slider, two checkboxes in 44px rows),
preflop 8, postflop and report 11: the strip's rows and the 32px text links (Change, Full report, Settings…). Phones: a Sims screen drops the site header as on PhoneHandStudy (‹ Sims
on the strip goes home); the grid stays square and full width; panels are tabs under it; the actions are the bottom
bar.

| | phone 390x844 | tablet 834x1194 | canvas |
|---|---|---|---|
| Sims home | app_phone_home_390x844 | app_tablet_home_834x1194 | design_phone_home_390x844 |
| Tournament setup | app_phone_tournament_390x844 | app_tablet_tournament_834x1194 | design_phone_tournament_390x844, design_tablet_tournament_834x1194 |
| Preflop, ICM | app_phone_preflop_390x844 | app_tablet_preflop_834x1194 | design_phone_sims_390x844 |
| Postflop | app_phone_postflop_390x844 | app_tablet_postflop_834x1194 | design_tablet_sims_834x1194 |
| Flop report under the strip | app_phone_report_390x844 | app_tablet_report_834x1194 | |

Spots: the smoke pages' (preflop: "Smoke FT", 6 left of 300, 500/1000(1000) **BB ante 1000 from the stack, blind
first**, ICM; postflop: Kh7d2c, pot 6bb, 20bb behind, small ranges, 40 iterations).

Differences from the canvas, and why:
- The tournament setup keeps the site header on phones (the board has its own "‹ Tournament setup · Change" row,
  which the page does not have yet; dropping the header would leave no way back).
- The strip's rows stay compact (the board's size) rather than 44px: a 44px row per action would make the sticky
  strip half the screen; every action is in the 52px bottom bar.
- Tablets get 44px controls only on touch screens (`pointer: coarse`); a small window on a desktop keeps the compact
  desktop controls (the TabletSims board's size).
