# Sims polish: every device and platform (2026-12-19)

Kevin: "UI should be top notch for every device and platform." The Sims pages (home, tournament setup, preflop / ICM
and postflop on the Sims screen, the reports) after the redesign (`results/sims_redesign_2026-12-19/`), checked in
three browser engines at every size below, the leftovers of its stage 5 fixed, and the check made repeatable.

Screenshots: `before_*` are the app as merged before this pass (76b865f), `after_*` this branch; `chromium_`,
`webkit_`, `firefox_` name the engine; the name ends with the page state and the size. Server: a fast-test
`theta-website` with a scratch root. Spots (the device check's, `smoke/devices.mjs`):
- tournament: the smoke page simspre's final table, "Smoke FT", 6 left of 300, 9 paid, 500/1000(1000) **BB ante 1000
  from the stack, blind first**, ICM, push / fold, solved by the Quick MTT form;
- postflop: Kh7d2c, pot 6.1bb, 37.71bb behind, BB vs BTN, flop b50 or all-in, turn and river b75 or all-in, small
  ranges, 40 iterations (the before run of `before_*_1440x900` and the first `before_chromium_*` set used 6bb / 40bb).

## Fixed

1. **All-in labelled as a bet ("b607").** Cause: UPI's `set_eff_stack` builds the tree with whole chips, so 37.71bb
   behind builds an all-in token of b37, and theta-study's `describe_action` compared it with the asked 37.71: not an
   all-in, so "Bet 37 (607%)" at the root and "b281" on the turn (`before_allin_b607_*`). Now the spot keeps the
   tree's own stack (`Spot::tree_stack`: `set_eff_stack`'s whole number, not `show_effective_stack`, the most put in
   along the tree, which the API golden postflop_report_settle_off caught) and every action is compared with it
   (`all_in_with_a_fractional_stack` in theta-study's spots tests). The screen and the reports also read a bet or raise
   that leaves under a chip and a tenth of the stack behind as the all-in, so older answers and report files saved
   with "bet 607" read All-in too (`sims_model.mjs`, `sims_report_model.mjs` checks). All-in shows the chips behind
   (All-in 37.71bb) in the strip, the head's legend, the bottom bar, the Hand table; short form "All-in" in the
   legend chips and the report columns (`after_allin_*`).
2. **Tournament setup on phones**: the PhoneTournament board's title row, "‹ Tournament setup" with the tournament's
   name under it and Change (opens Quick MTT | Tournament | Cash), sticky; the site header goes as on the other Sims
   screens (`.app:has(...)`; an engine without :has keeps the header, nothing lost). `before/after_chromium_tournament_phone_390x844`,
   `after_webkit_tournament_phone_390x844`.
3. **Slider labels overlapping at 834px**: "Final table · 6" and "In the money · 9" were drawn on top of each other.
   Each mark is anchored by its own place (flush left at 0, flush right at the end) and a mark that would touch the
   one before drops to a second row, measured again on resize. `before/after_chromium_tournament_tablet_834x1194`.
4. **Range grid past the window's bottom** on a tablet turned to landscape (1194x834: 476px grid, 40px under the
   edge) and not square at 1366x1024 (671x678): the grid's size moved the head above it, which nobody measured again.
   fitGrid measures until it holds and runs again when the strip or the head changes height.
   `before/after_chromium_preflop_tablet_1194x834`, `..._postflop_tablet_1366x1024`.
5. **Short landscape windows** (under 600px tall, 641-1099px wide: a phone held sideways at 844x390, a laptop at 200%
   zoom, a small window): the grid could not fit under the header and strip. Now the site header goes, past and next
   cards show only the action taken, the grid takes the left of its card with the head and the switches beside it,
   down to 200px with the hands' names only. `before/after_chromium_postflop_phone_landscape_844x390`,
   `before/after_chromium_preflop_zoom_200_of_1440x900`.
6. **Contrast (WCAG AA)**: the greys of player names, notes ("Reading every turn card…", "No flop report yet."),
   zero-frequency rows, folded seats, the bb under each stack, the home's empty lists and about line (#8A8A8A /
   #9A9A9A, 3.45:1 and 2.8:1) are #6B6B6B (5.3:1); the app's `--text-3` is #6b6e74 (5.1:1, was 3.3:1); the runout
   cards' ink is black or white by the card's heat colour (white on the pale reds was 3.1:1); the Each combo cells
   are lighter with darker text (3.6:1 before); the ⌘↵ hint in a primary button is no longer faded.
7. **Touch targets (44px on `pointer: coarse`)**: the logo and the top bar's sections (Play was 42px wide), the
   players-left slider (16px tall), Change / Full report / Settings… in the panels and the reports (32px), and the
   selects, which Safari draws at its own fixed height whatever min-height says: on touch the Sims selects are drawn
   by the page (44px, the arrow from two gradients; the app's CSP allows no data: images). No key hints on screens
   without a keyboard.
8. **Safe areas**: `viewport-fit=cover`; the app keeps clear of a notch and the status bar (`env(safe-area-inset-*)`
   on the shell), the bottom bars (the Sims screen's action bar, the tournament setup's Solve bar) of the home
   indicator; the shell is `100dvh` (100vh before: on a phone that includes what the browser's toolbar covers, so the
   bottom bar sat under it), 100vh kept as the fallback.
9. **A wide fallback font** (Linux's DejaVu Sans, checked with Verdana): the ICM pressure table's numbers ran into
   each other (fixed-width columns: now sized to their numbers) and the runout cards' "10♠" overflowed its card (the
   text now scales with the cards, `cqw`); under 900px the breadcrumb shows only the page's own name (it cut
   "Tournament setup" at 720px), with the full name as its tooltip; no keyboard-shortcuts button on touch screens.

## The device and engine matrix

`results/gui_merge_2026-12-16/smoke/devices.mjs` (with `device_audit.js`, the successor of the stage 5
`phone_audit.js`): every state (home, tournament setup, preflop solve, postflop solve, the turn after a bet and a call,
the flop report under the strip) at every size, per engine:

| | sizes | Chrome 159 (the installed Google Chrome) | WebKit 18.2 (Playwright's) | Firefox 132 (Playwright's) |
|---|---|---|---|---|
| phones, touch | 360x780, 390x844, 430x932, 844x390 | pass | pass | pass (touch, no mobile emulation) |
| tablets, touch | 834x1194, 1194x834, 1024x1366, 1366x1024 | pass | pass | pass |
| laptops | 1280x720, 1440x900 | pass | pass | pass |
| desktops | 1920x1080, 2560x1440 | pass | pass | pass |
| 200% zoom | 1280x720 (640x360), 1440x900 (720x450) | pass, one known limit | pass, one known limit | pass, one known limit |
| a small window | 834x1194 with a mouse | pass | pass | pass |
| keyboard focus | 30 Tab stops on the Sims screen | pass | pass (Alt+Tab, Safari's way) | pass |
| grid still while panels fill in | after the postflop solve | pass (0px) | pass | pass |
| wide font (Verdana for DejaVu Sans) | every size | pass (after the fixes in 9) | not run | not run |

Each state x size checks: no sideways scroll; no text over text; no text cut by its box or ending in "…"; WCAG AA
contrast of every visible text (disabled and aria-hidden text left out, as WCAG does); on touch, every control 44px
(the strip's compact rows counted apart, the README's exception of stage 5: the bottom bar repeats them at 52px; heat
maps keep their cells: the range grid, the card picker, the runout hotness); the range grid square, whole in the
window and not scrolled to; on the turn, no size written as bNNN (an all-in) and the all-in as "All-in NNbb"; no
runtime error. Final run: every engine passes every state at every size, 282 page states (`devices_all_engines.json`,
with each audit's numbers: sideways overflow, the strip's compact controls, the grid's size and so on); keyboard focus
visible on all 30 Tab stops in each engine; the grid moved 0px while the panels filled in.

The one known limit: a phone-width window under 400px tall (a 1280x720 laptop at 200% zoom, 640x360 CSS px) has the
phone layout, whose grid (240px at least) and the 52px bottom bar cannot both fit under the strip: the grid needs a
short scroll there (`after_chromium_turn_zoom_200_of_1280x720`). The tool reports it as "known limit", not a failure.

Repeatable: `node devices.mjs` (every engine installed, every size, about 6 minutes), `DEVICES_QUICK=1` (the web
gate's set: Chromium at 390x844 and 834x1194 touch, 1280x720, 1920x1080 and 200% of 1280x720, WebKit at 390x844
touch, Firefox at 1440x900; about 2 minutes on this loaded Mac), wired into the web tier as the smoke page `devices`. Needs the npm
package `playwright-core` 1.49.1 (now an optional dependency of the smoke folder) and, for WebKit and Firefox,
Playwright's browser builds in `~/Library/Caches/ms-playwright` (webkit-2104, firefox-1466); without them those
engines are a note, without `playwright-core` the page is a note, so a machine without them still gates. Playwright's
own downloader hung on this Mac (twice, at 14 MB); the builds were fetched with curl from the URLs
`npx playwright install --dry-run` prints and unpacked there with an `INSTALLATION_COMPLETE` marker. Chromium is the
installed Google Chrome (`channel: 'chrome'`).

## Platforms not run here, and what differs there

- **Safari on iOS / iPadOS and the macOS desktop app's WKWebView**: not run on devices; Playwright's WebKit 18.2 on
  macOS is the same engine (it passed every size, with touch and mobile emulation). Not emulated: the real safe-area
  insets (no notch in a headless browser; the CSS is in place and checked by reading it), iOS's own select pickers,
  the toolbar collapsing (100dvh handles it), the number inputs' spinners (macOS WebKit draws them, iOS does not).
- **WebView2 (the desktop app on Windows)**: Chromium; everything used (:has, container queries, `dvh`, `env()`,
  `appearance: none`) is there since Edge 108. Fonts: no Helvetica Neue / Helvetica on Windows, so Arial (narrower
  than Helvetica Neue: no new truncation).
- **WebKitGTK (the desktop app on Linux)**: WebKit; :has from 2.36, container queries and `dvh` from 2.40 (Ubuntu
  22.04 and later ship 2.44+). Where :has is missing the Sims screens keep the site header (the rule is dropped
  whole) and the ‹ row still works. Fonts: without Helvetica or Arial the page falls back to DejaVu Sans, much wider;
  `DEVICES_WIDE_FONT=1` swaps in Verdana (as wide) to check for cut labels: it found two overlaps (fixed, item 9) and passes now in Chromium at every size.
- **Scrollbars**: the strip uses `scrollbar-width: thin` (Firefox, Chromium 121+); WebKit ignores it and shows its
  own overlay scrollbar (macOS) or a classic one (GTK): the strip has 4px under its cards for it. No
  `::-webkit-scrollbar` styling and no `backdrop-filter` in the Sims CSS.
- **OS large text**: not testable as such. Browsers apply it as page zoom (Safari's text size, Android Chrome's
  accessibility text scaling, desktop zoom), which the 200% sizes cover; iOS Dynamic Type does not reach a page that
  uses pixel fonts (the app does).
- **Real touch hardware, a hardware keyboard on iPad, VoiceOver / TalkBack**: not run.

## Found, not fixed here (engine)

The whole-chip tree also rounds the bets: pot 6.1bb with b50 builds a bet of 3 (49%), a stack of 37.71bb an all-in
of 37; the solve is of that tree, a hair off the spot asked (UPI's `set_eff_stack` and bet tokens take whole chips,
as Pio's do; theta-pio). Postflop spots with fractions of a bb (the preflop handoff's 37.71bb, 6.1bb pots) would want
the tree in finer units (chips x 100, as Pio users do by hand). A solver change, left for Kevin to decide.

## Tests

- theta-study: `spots::tests::all_in_with_a_fractional_stack` (a 37.71bb stack: one all-in at the root and on the
  turn after a bet and a call, labelled All-in).
- node: `sims_model.mjs` (52 checks, +1: a b37 of 37.7 with allin false is All-in), `sims_report_model.mjs` (67, +1:
  a saved "bet 607" is All-in).
- jsdom smoke (`node run.mjs`): home 25, tourney 19, sims 40, simspre 42, sims-reports 50, report 10, postflop 20,
  preflop 12, w5-shell 30 checks, all pass; the new page `devices` (6 checks, 87 s with the quick set) passes.
- devices: above.
