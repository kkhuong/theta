# Play vs theta: the redesigned screen (2026-12-18)

The Play screen rebuilt from the approved design boards (canvas `Play.dc.html`, `PlaySetup.dc.html`,
`PhonePlay.dc.html`, `Play9.dc.html` / `PhonePlay9.dc.html` for the seat map; notes "tablemap" and "data") in the
app's own plain JS/CSS: `crates/theta-server/web/app/js/play.js` (page), `js/playmodel.js` (model, no DOM),
`app.css` (section "Play vs theta"). Docs: docs/GUI.md (Play), docs/USAGE.md §18, docs/reference/play.md.

## Screenshots

`app_*` are the app (headless Chrome against a fast-test `theta-website`, a live match at 100/200(200), seed 11,
theta at 10s); `design_*` are the canvas boards rendered at the same sizes (a small dc runtime: sc-if, sc-for,
{{ }} bindings, renderVals()). No console errors in any run; no horizontal scroll at 390px.

| State | 1440x900 | 1280x720 | 390x844 |
|---|---|---|---|
| New match (session / match) | app_setup_session, app_setup_match (design_setup_match) | | app_setup_match |
| Your move on the flop | app_table (design_table) | app_table (design_table) | app_table (design_table) |
| theta tanking (ring, "Thinking 1.3s") | app_thinking (design_thinking) | | |
| Hand over + Review tab | app_review | app_review | app_finished, app_review (sheet) |
| Session tab | | | app_session (design_session at 1440) |
| Amounts in chips | app_chips | | |
| Review at 1920x1080 | app_review_1920x1080 | | |

The review grid is measured on screen at every desktop size (top / bottom px): 1280x720 455 / 700, 1440x900
455 / 865, 1920x1080 545 / 955: the whole 13x13 grid without scrolling.

## What the API gained (additive only)

- `play_structures` (new operation, no arguments): the presets turbo / hyper / live with name, starting stack, level
  length and every level's `sb, bb, ante, ante_type`, `blinds` (compact) and `stack_bb`. Golden case
  `play_structures` recorded.
- `hand.blinds` (compact form) and `hand.big_blind` (chips) in every table view; `tournament.blinds`,
  `tournament.next_blinds` (null at the last level), `tournament.level_length_ms` (minutes levels);
  `stats.tournament.by_level[].level_blinds`. `theta_play::session::blinds_text` writes `100/200(200)` (BB ante, either
  order), `100(25)/200(25)` (ante from everyone), `100/200` (none).
- Goldens re-recorded only for the new keys: `goldens_key_diff.txt` (every difference is an added key; no value
  changed). CLI goldens `ops_list` / `ops_json` gained the operation's line; docs/operations.md regenerated.

## Tests

- `crates/theta-server/tests/play_model.rs` + `play_model.mjs`: 81 checks of the model in node (blinds both ways,
  CSV / compact / JSON import, levels table by time / hands / fixed, form problems, bNN / rNN incl. the requested r33 = 4bb
  and r55 = 5.9bb example, chips order, bet-button labels, size field in bb and chips, review labels, unsettled,
  seat map heads-up and the design's 9-max phone coordinates, seat tags), then the form's play_new requests sent to
  theta-api (must be accepted) and the new view keys checked.
- `crates/theta-play/tests/play.rs` `blinds_in_the_compact_form`.
- jsdom page smoke `results/gui_merge_2026-12-16/smoke/pages/play.mjs` (54 checks, run by integrate.sh's web tier):
  every form edit (stack, antes, presets, pace, typed levels kept while one is half typed, add / remove, import),
  the bet panel (chip, −/+, field out of range, slider to all-in, key 1, bb / chips), two hands played with N, review
  with an unsettled decision (shown, not graded, no best), history, session, a hyper match with level strip, pause and
  resume.

## Differences from the canvas design, and why

- The app keeps its own top bar (Preflop … Import, ⋯) instead of the board's site header (Sims / Play / Review /
  Tools), which belongs to the later app-wide redesign. On phones the bar stays (44px) with its nav scrolling inside
  it; the Play screen below still fits 390x844 without scrolling.
- The felt is a flat `#EAF1FA` and the tank ring an SVG stroke, not the boards' radial / conic gradients (no
  gradients rule); the look is the same.
- The dealer button sits beside the seat (right, middle) rather than at its lower corner: the tag under the seat
  ("Posts 0.5bb", "Bets 2.25bb") collided with it in real hands. theta's bet chip sits a little nearer the centre
  (46% instead of 34% of the way) so it never covers theta's tag.
- Added where real play needs them and the boards had no state: Pause / Resume in the level strip, the hand-over
  state (result, all-in equity and EV, Review, Next hand), paused and match-over states, a "Table" button closing the
  phone review sheet, × to remove a custom level, custom ante fields, a warning line when the form cannot deal.
- The board's "Back to your move" button (a canvas demo control) is not in the app: theta to act shows only that.
- Review decisions on windows up to 960px tall show street + verdict chips in one row (the action is in the detail
  and the tooltip) so the grid fits without scrolling; taller windows show the full rows of the design.
- Seats, cards and chips scale (down to 72%) with the felt on short windows, so the table and the bet panel fit
  1280x720.
- 9-max: only the geometry (`seatMap(n)`, desktop ellipse and phone columns, tested against the board's coordinates);
  the engine is heads-up, so the screen draws two seats.
