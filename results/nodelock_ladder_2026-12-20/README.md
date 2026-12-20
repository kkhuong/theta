# Exploit ladders (node-lock ladders) in Theta, 2026-12-20

Kevin's brainstorm idea 8: "what if villain over-folds / under-bluffs" ladders inside Theta, after the GTO Wizard
nodelock method in `../poker-coach/tools/NODELOCK.md` (lock the whole node, lock the player's earlier node at theory,
lock composition not only frequency; ladders +5 / +10 / +20 points; report lines and EV).

## Mockups (`mockups/`, static HTML on the app's own `app.css`, shot with headless Chrome at 1440x900)

Numbers in the mockups are illustrative: the GTO Wizard experiment #5 of NODELOCK.md (Q86hh, BTN 2x vs BB call, 40bb
chip EV, BB ante 1bb from the stack, flop pot 5.5bb, BB over-folds vs b33); the 13x13 mixes are synthetic.

| File | Design | Verdict |
|---|---|---|
| `setup.png` | the Exploit… dialog (player, leak, steps, earlier nodes at theory, accuracy, estimate) | used by A; B puts the same fields in one row |
| `a_side.png` | A: the ladder as a table in the side panel under Lock this decision | compact, but 340 px leaves no room for the reply by hand class |
| `b_center.png` | **B: a fourth grid view, Ladder, in the centre: one column per step with the reply's bar, mix and 13x13 by hand class, EVs, then the lines that change most** | **recommended and built**: shows composition (which hands the other player changes), not only frequency; same place as Best response / Insights |
| `c_dialog.png` | C: one wide dialog with setup and a step table | blocks the tree; no per-class view |

Kevin can ask for A or C instead; the model (`laddermodel.js`) is shared, so only `ladder.js` would change.

## What was built

- Engine: `crates/theta-postflop/src/ladder.rs` (the lock of a step: leak, order, points; pure, unit tests).
- Service: `crates/theta-study/src/spots/ladder.rs` (`postflop_ladder`, `postflop_ladders`): private exact copy of the
  spot (spilled to a file when memory is short), earlier decisions of the player at theory, steps solved in turn
  warm-started, replies per hand class, lines that change most on the street, step trees saved, ladders kept with
  the spot and in its `.theta` save.
- API / CLI: the two operations (theta-api, `docs/operations.md`), `theta postflop ladder FILE ...`; `docs/USAGE.md`.
- App: the Ladder view (design B), `docs/GUI.md`.
- Tests: `crates/theta-postflop/src/ladder.rs` (lock construction), `crates/theta-api/tests/ladder.rs` (whole node,
  call-EV composition, earlier node at theory, spot untouched, save / load, CSV, refusals, an under-bluff ladder),
  golden `crates/theta-api/tests/golden/cases/postflop_ladder.json`, the UI model
  `crates/theta-server/tests/ladder_model.rs` + `.mjs`.

## Example (`example/`): a turn over-fold ladder

Settings: board Qh8h6c 2s, pot 9.14bb, stacks 35.68bb behind (BTN 2x vs BB call at 40bb with BB ante 1bb from the
stack, flop b33 called; illustrative), BB (OOP) range `bb_range.txt`, BTN (IP) range `btn_range.txt`, bets 33 / 75 %,
raise 60 %, cap 2, chip EV, accuracy 0.3 % of the pot. Theta's own sizes round to whole chips (b77 is the 75 %
bet). Line: BB checks, BTN bets b77, BB to act; leak overfold (calls become folds, lowest call EV first), steps
+5 / +10 / +20, BB's turn check held at theory. `theta postflop ladder base.theta --line "check, bet 75" --leak
overfold --steps 5,10,20 --accuracy 0.3` (`ladder.txt`, `ladder.csv`, `ladder.json`; the `.theta` trees are not
kept here). Base solve 7.3 s; the whole ladder (three solves) 12.6 s wall, 285 MB peak (M3 Pro).

| Step | BB vs b77 (f / c / r61) | BTN after BB x (x / b33 / b77) | EV BB | EV BTN |
|---|---|---|---|---|
| Theory | 51 / 40 / 9 % | 44 / 1 / 56 % | 3.28 bb | 5.86 bb |
| +5 | 56 / 35 / 9 % | 39 / 4 / 57 % | −0.01 | +0.01 |
| +10 | 61 / 30 / 9 % | 21 / 4 / 75 % | −0.12 | +0.12 |
| +20 | 71 / 20 / 9 % | 6 / 7 / 87 % | −0.59 | +0.59 |

As in NODELOCK.md #5: BTN's strategy swings long before the EV does (+10: checks 44 → 21 % of the time, worth
0.12 bb); +20 is worth 0.59 bb (6 % of the pot).

## The app (`app/`, the real page, `app/shots.mjs`)

A river spot (Ks9d5c2h2d, pot 20, stacks 40, bets 50 / 100 %, raise 100 %; the API golden's spot, chip EV, no ante:
a fixture) solved through the API; the postflop page at BB (OOP) facing BTN's b50 after the check; Run ladder with
over-folds +5 +10 +20. `ladder_setup_1440x900.png` (the view before a run), `ladder_1440x900.png` and
`ladder_1280x720.png` (the ladder: BB folds 38 → 43 / 48 / 58 % of the time; BTN after BB x bets b50 17 → 24 / 31 /
53 %; BTN +0.05 / +0.21 / +1.07 bb), `ladder_step20_1440x900.png` (the +20 column clicked: its saved tree on the
page, the locks bar listing BB's check at theory and the locked decision). No page overflow sideways. Step trees go to
`work/ladders/<time>/` in the server's folder (a confined server refuses files outside it).
