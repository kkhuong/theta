# Auto sizes completed: EV, EQ, EQR and the split of actions, 2026-12-23

Branch `theta-autosize-complete`, from `theta-cloud-autosize-ui-1223` (f8b40f157); that branch's review fixes (5f90c60b9, `results/auto_sizes_screen_2026-12-23`) are merged in.

## Merged with the review's fixes

The review had found the first two points of the next section too. How each overlap was resolved:

- `http.rs`: the review's version as it is, one entry per file (the automatic merge listed both files twice).
- Size menu: the review's `menuOf`, `chipsOf`, tooltips and kept extra chips replace this branch's `menuChips`, which did the same without keeping a switched-off extra size.
- Percentages and bb: the review's formatting (it also covers "−0bb"); this branch's time format stays.
- CSS: the block, with this branch's additions, sits before the Sims section.
- Model tests: the review's menu checks replace this branch's; the rest of both are kept. The smoke page now covers a size without a fixed chip.

## What changed

- `postflop_auto_sizing` (additions only; every earlier field keeps its name and value):
  - `decisions` in every solve (`rich`, `simplified`, each stage's `rich`, each round's `solve`): the root and IP's decision after a check, with both players' EV (bb, % of the pot), EQ and EQR and the frequency of each action. Read
    by `node_report`, the reader behind `postflop_node`; no second formula.
  - `split` per slot (`chosen`, each round's slots): the shares of the all-in, the sizes, check or call, and fold. One function (`shares`) now gives `use` and `split`; it replaces two copies of the same loop.
  - `auto_sizing` in the progress of a job: street, stage, round, part, step, fraction of the whole run.
- Cancel: the run used to go on through its remaining solves, each cut short at once, and return their figures as a result. It now ends with "stopped before there was a result".
- The screen: Chosen sizes with check, call and fold, First decisions (full menu against chosen sizes), EV / EQ / EQR.

## Found on f8b40f157 and fixed here

- `autosizing.js` and `autosizingmodel.js` were not in the server's asset table: the screen answered 404 on every build without `THETA_WEB_DIR`, and theta-server's `every_web_file_is_embedded` fails on that commit.
- The size menu of a preset left out sizes without a chip (b55, b83), and before a run, or after switching presets, showed another preset's sizes.
- The form's accuracy, iterations and threads were not sent.
- With no spot saved, Run stayed on beside two messages.
- Percentages had two formats (0.0% and 0.00%) and two minus signs; a run under half a second read "0 s".
- On a phone the results were below all the settings and the tables did not fit.

No defaults and no size menus were changed.

## Tests

Settings of the comparison (`crates/theta-api/tests/auto_sizing.rs`): chip EV, pot 10, no ante beside the pot (a synthetic spot, not a preflop line), stack 30 behind, CPU, 2 threads, f32, chip unit 0.01, accuracy 0.8 % of the pot, at most
400 iterations. OOP `AA,77,AKs,KQs,QJs,JTs,T9s,87s,65s,A5s`, IP `KK,99,AQs,KJs,QTs,J9s,98s,76s,A7s`. Flop bets b33, b75, all-in; first raises r55, all-in; turn b75, no river bets; one bet and one raise size kept, one round.

Each flop's full menu and chosen sizes are solved again by an ordinary `postflop_solve` whose menus the test writes itself, and both decisions compared with `postflop_node`: EV within 0.002, EQ within 0.0001, EQR within 0.0003, frequencies
within 0.002. Checked beside it: the root's EV is the game value, EQR = EV / (EQ x pot), the two EVs add up to the pot, the two EQs to 1, the frequencies to 1, and a bet slot's `split` is its decision's frequencies.

| case | board | stack | result |
|---|---|---|---|
| dry | Ks7d2c | 30 | pass |
| connected | Ts9d8c | 30 | pass |
| two-tone | QsJs4d | 30 | pass |
| monotone | Kh8h3h | 30 | pass |
| paired | 9s9d4c | 30 | pass |
| short stack (b75 over the stack) | Ks7d2c | 4 | pass |
| all-in the only bet | Ks7d2c | 1 | pass: figures present, no other sizes (not compared with another solve) |
| a river card takes OOP's last kings | KsKh7d2c, turn and river | 20 | pass: splits add up to 1, no NaN (not compared with another solve) |

Other new tests: a player with no hands left at a decision has nulls (OOP nodelocked to bet everything, then the check); a slot without reach has no split; progress names the solve and never goes back; a cancel in a solve and one while sizes
are measured both end the run and leave no solve open.

Suites (`fast-test` profile, Linux, 4 cores, CPU only): theta-study, theta-api, theta-server and theta-cli: 563 tests passed in the full run, 15 ignored, 2 failed and pass now:
- `cli_golden`: the operation's description changed; `ops_list` and `ops_json` re-recorded (212 characters each, nothing else).
- `api_golden_0` (case `models_vault`): the machine had no `sqlite3` program; passes with it installed, same code.

The golden `postflop_auto_sizing` was re-recorded: `decisions` (6 places) and `split` (8 places) added, no recorded value changed or removed. The web model test had 50 checks (54 after the review below); the smoke page `autosizing` (new) 16 of 16 (17 after it). `check-docs.sh`: nothing
missing. `check-arch.sh --strict`: 0 violations. Clippy: no warning on the files changed.

Cost: reading the two decisions took 2.2 s per solve on a flop tree with wide ranges (1.3 s the root, 0.9 s after a check; EQ runs every turn and river); not timed on its own on turn and river spots, whose whole runs are below. The operation reads every
solve, up to 5 for one street.

## In the browser

Chromium (Playwright), 1440 x 900 and 390 wide, `theta-website` with its embedded files, real solves. Chip EV, pot 6bb, BB against BTN, no ante beside the pot. Screenshots were looked at and not kept:

| run | settings | time | seen |
|---|---|---|---|
| river, desktop and phone | Kh7d2c5s9h, 20bb behind, preset Theta | 0.4 s | four decisions, each split full; no sideways scroll |
| turn and river, desktop | QsJs4d8c, 15bb, GTOW MTT 20bb SRP, accuracy 1 % | 3.3 s | nine decisions; Open solve shows the same EV, EQR and frequencies on the Sims screen |
| turn, phone | as above, turn only | 5.8 s | results first, rows as cards |
| flop, desktop | Ks7d2c and 9s9d4c, 20bb, GTOW MTT 20bb SRP, accuracy 1 %, the test's ranges | 14 to 39 s | bar moves through each solve (0, 10, 15, 18, 20, 40, 50 ... 100 %) |
| very short stack | Kh7d2c5s9h, 0.5bb | 0.2 s | only all-in and check; no rows for raises nobody can make |

Also: no spot saved (Run off, a link to the Postflop page); a bad range (the server's message under the bar); an ICM form (refused); Stop in a flop solve (idle again after 0.8 s, no result, no job left); leaving the page while it runs (no job left).

## Not checked

- Runs of many minutes and wide-range flops with the full Theta menu (memory and time); the longest here was 39 s.
- Real phones, Safari and Firefox; the desktop app.
- GPU devices: the solves here ran on the CPU. The reading is the same code for any device, after the solve.

## Known limits

- Decisions are the root and IP's after a check. Others (facing a bet, later streets) have their split per slot; their EV, EQ and EQR are in `postflop_node` on the open solve, for the chosen sizes only.
- Dropped sizes lists the last round's menu, so sizes dropped in an earlier round are not in it (as before).
- The ante is not shown: the operation takes the pot as given.

## Independent review (2026-12-24)

Reviewed at e6b175777 (what is new since 5f90c60b9) by a session that did not write it. Found and fixed on this branch (1 to 3 with tests):

1. **With a live game's caps (cash games) two bets could have one name.** Pot 10, largest bet 4: the 3.3-chip b33 and the 4-chip capped
   bet were both `b33`; the screen dropped one of them, and the sizing could never keep the capped bet. The same with a smallest bet and with
   raises lifted to a full raise. A bet now has the name of the menu size that plays it, each size put through the tree's own limits; the
   menu's all-in, cut to a largest bet under the stack, reads Max bet on the screen. The naming is older than this branch, `decisions` made it
   visible. Without caps nothing changes (three tests in `crates/theta-api/tests/auto_sizing.rs`).
2. **A menu without the all-in, with a size over the stack, could end with nothing chosen** and a last solve on the spot's own sizes. It keeps
   the all-in that size plays. Also older than this branch, with a test.
3. **Stop pressed right after Run did nothing**: the job had no number yet, so the cancel was lost and the run went on to its end. The fault was in
   `runJob` (`ui.js`), which every screen's jobs use (model test and smoke page).
4. A cancel while the last solve's figures were read gave a result all the same. It ends the run now; no test hits that moment (by reading).
5. Leaving mid-run could say "Stopped" and clear the status line on the next page (by reading; not seen in Chromium).

Checked:

- **Figures** against ordinary `postflop_solve` runs with menus written separately from the author's test: two rivers (one with rake), two turns, a flop
  and a river with a largest bet, full menu and chosen sizes, both players at the root and after a check. Largest differences: EV 0.0005bb, EQ 0.00004,
  EQR 0.00005, frequency 0.00005, which is rounding.
- **Cancel** at 2, 30, 60, 80, 90 and 96 % of a flop run: always the stop message, within 1.8 s, no solve left open. In Chromium: Stop at once,
  Stop then a second run, leaving mid-run (job cancelled).
- **Bad input** in Chromium: bad, empty and blocked ranges, a doubled board card, no pot, no stack, two board cards: a message, no crash. Desktop
  and 390 wide: nothing scrolls sideways.
- **Golden:** `decisions` (6) and `split` (8) added, every other value and the key order the same.
- **The merge:** the five fixes of the earlier review still work.
- **The two earlier failures:** `cli_golden` failed because the operation's description changed and its recorded text had not been re-recorded
  yet; `api_golden_0` needs the `sqlite3` program (reproduced here without it: "the sqlite3 program: No such file or directory").

**Suites** (`fast-test`, Linux, CPU) on the final code: theta-api, theta-study, theta-server and theta-cli, 568 passed, 15 ignored, 1 failed because of how it was
started: `sigint_writes_the_hands_with_changes` ran in a shell's background job, where SIGINT is ignored and child processes inherit that. With
SIGINT ignored on purpose it fails the same way every time; started normally it passes. `check-docs.sh`, `check-arch.sh --strict`, `pre-ci.sh`, secret and path scans pass (pre-ci warns that
`http.rs` is not rustfmt-clean; neither is main's).

**Merge:** after the seven branches ready before it (order in the merge plan), onto main b719fb80f: no conflicts, and the merged golden keeps every value main has. On that merged tree the
Auto sizes tests (14), the whole API golden, the CLI golden and all of theta-study and theta-server (161) pass.

The fixes were checked by a separate agent, which found faults in the first three versions of the caps fix (all fixed) and none in the last, over
917 random spots.

Not checked: GPU devices, Safari and Firefox, a real phone, runs of many minutes. No GPU code changed, so no Mac check is owed.
