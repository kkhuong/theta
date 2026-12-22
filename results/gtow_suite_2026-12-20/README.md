# Theta's GTO Wizard match suite and the `gtow_library` tree preset (2026-12-20)

The owner chose brainstorm ideas 1 (a GTO Wizard match suite to run before releases) and 2 (a GTO Wizard-style tree
preset). Theta solves GTO Wizard library spots on GTO Wizard's own trees and grades the answers against GTO Wizard's;
the preset builds GTO Wizard's library tree for any heads-up single-raised pot and is measured on the same spots.

All spots: GTO Wizard library `MTTGeneral`, 8-max MTT ChipEV, no rake, **ante 0.125bb from every player, taken from the
stack** (1bb dead; depth X.125bb before posting). Postflop: UTG-CO fold, BTN opens to 2.3bb, SB folds, BB calls
(40.125bb; pot 6.1bb, 37.7bb behind on the flop). Heads-up: `MTTHUGeneral` 5.125bb push/fold.

## Part 0: GTO Wizard reads (stopped by HTTP 429 at read 5)

Planned breadth-first (about 500 reads, one at a time, 2.5 s apart, 20 s between spots, capped at 600): the six
textures at 20bb (flop root, IP after check, OOP vs the c-bet, turn roots of the main lines, the river subtree), a
40bb 3-bet pot on three flops, and GTO Wizard's per-runout river menus (13+ river cards after turn X-X) on the five
40bb flops other than K72 plus per-turn-card menus on the main c-bet line of all six. GTO Wizard answered **HTTP 429
on the 5th read**: the account was still rate-limited from the previous night's K72 crawl (1,370 reads). Per the
library-mode rule every request stopped there; nothing was retried. Read and kept (per combo, all 1,326 combos:
`fixtures/gtow/suite/reads_2026-12-20.json`, README in `fixtures/gtow/`): two preflop menus (20bb BTN first in:
fold 54.0 / limp 12.9 / open 2bb 28.0 / jam 5.1 % of the time; 40bb BB vs the 2.3bb BTN open: fold 22.8 / call 59.2 /
3-bet 9.2bb 12.3 / jam 5.6) and two flop roots (20bb SRP Ks7d2c: BB checks 99.2 %, b33 0.8 %; 40bb 3-bet pot
Ks7d2c, pot 19.9bb, 30.8bb behind: BB c-bets b25 51.4 %, b50 40.1 %, b10 7.0 %, checks 1.5 %). The suite therefore
runs on the data already saved (`fixtures/gtow/`, `fixtures/gtow/k72_exact/`); the 20bb and 3-bet-pot spots wait for
GTO Wizard to allow reads again (the gtow_ref.js 1.2 job is ready: `poker-coach/tools/gtow_ref.js`).

## Part 1: the match suite

`scripts/gtow_suite.sh --theta BIN [--tier quick|standard|full]` (`scripts/gtow_suite.js`; USAGE.md section 11,
agents.md section 9). Each check runs `scripts/compare_gtow.js` (tree diff on every saved node first, then strategies,
EV, EQ, EQR and the EQR check) and is graded:

| Check kind | Tree | Pass / warn: EV gap (% of the pot, each player's root range EV) | root action totals (max gap, pts) | per-class strategy (mean, pts) |
|---|---|---|---|---|
| exact | GTO Wizard's, node for node (rivers; the K72 turn on GTO Wizard's per-runout rules) | 0.3 / 0.6 | 3 / 6 | 5 / 8 |
| approx | the solved street is GTO Wizard's, the rivers below are not (preset or saved menus) | 0.6 / 1.2 | 8 / 12 | 10 / 15 |
| push/fold | exact enumeration | 0.002 / 0.005bb | 0.1 / 0.5 | - |

Why these limits: GTO Wizard solves its 8-max library to 0.3 % of the pot (its catalog's accuracy), so two
equilibria of one tree may differ by about that in EV; mixes of indifferent hands are not unique (river per-class gaps
of 2-6 points with identical EVs, `results/gtow_reference_2026-12-17/`), so the per-class mean is looser than the
action totals. On the K72 turn, GTO Wizard's root mix costs 0.013 % of the pot in Theta's tree
(`results/gtow_exact_trees_2026-12-19/`): 1-2 points of root frequency are noise. A tree difference or an EQR-check
failure always fails. The IP node after the check is graded like the root where GTO Wizard's frequencies were saved.

Run 2026-12-20 03:29 (tier `full`, this branch's fast-test build, `THETA_THREADS` 8, other agents' work running:
the seconds are not timings): **all 14 graded checks pass**; the 6 controls were graded too (that run predates
making them informational: 2 of them, K72 and QQ5 with the saved river menu, fail the approximate limits, which is the
point of the preset). Full table with the root and IP-node frequencies: `suite_full.txt`.

| Check | Tree | EV gap (% of the pot; push/fold bb) | root: largest action gap (pts) | IP after check (pts) | per-class mean (pts) | GTO Wizard / Theta at the root (% of the time) | Verdict |
|---|---|---|---|---|---|---|---|
| heads-up push/fold 5.125bb | same | 0.0012bb | 0.0 | - | 0.0 | SB jams 75.87 / 75.87, BB calls 67.72 / 67.72 | pass |
| river Ks7d2c 4h 9s | same (16 decisions) | 0.007 | 0.8 | 0.1 | 2.6 | check 49.4 / 50.1, b20 35.4 / 34.6, all-in 15.2 / 15.3 | pass |
| river Ah9d4c Js 2h | same | 0.004 | 0.3 | 0.1 | 2.2 | check 55.4 / 55.1, b75 30.8 / 31.1, all-in 13.8 / 13.8 | pass |
| river Qs8s3s 2d 7h | same | 0.005 | 0.9 | 0.2 | 2.7 | check 48.9 / 49.9, b75 48.9 / 48.0, all-in 2.2 / 2.2 | pass |
| river 6d5c4h Kc 9d | same | 0.004 | 0.6 | 0.1 | 3.5 | check 45.3 / 44.7, b20 29.9 / 30.6, all-in 24.8 / 24.7 | pass |
| river QsQd5c 8h 2d | same | 0.014 | 0.0 | 0.1 | 3.2 | check 55.9 / 55.9, b20 36.8 / 36.8, all-in 7.3 / 7.3 | pass |
| river Th9h6c 2d 3s | same | 0.003 | 0.2 | 0.5 | 3.5 | check 8.0 / 8.2, b20 61.5 / 61.3, all-in 30.5 / 30.5 | pass |
| turn Ks7d2c 4h, GTO Wizard's exact per-runout tree | same (59) | 0.218 | 1.5 | 1.5 | 4.6 | check 82.7 / 81.2, b20 17.3 / 18.8 | pass |
| turn Ks7d2c 4h, preset rivers | same | 0.133 | 3.0 | 3.7 | 4.6 | check 82.7 / 79.7, b20 17.3 / 20.3 | pass |
| turn Ah9d4c Js, preset | same | 0.072 | 0.1 | 1.0 | 0.1 | check 100.0 / 99.9 | pass |
| turn Qs8s3s 2d, preset | same (71) | 0.083 | 0.3 | 4.1 | 1.0 | check 97.0 / 97.1, b20 2.2 / 2.4, b50 0.8 / 0.5 | pass |
| turn 6d5c4h Kc, preset | same | 0.021 | 0.5 | 4.0 | 0.5 | check 100.0 / 99.5 | pass |
| turn QsQd5c 8h, preset | same | 0.085 | 0.1 | 5.8 | 0.1 | check 100.0 / 99.9 | pass |
| turn Th9h6c 2d, preset | same | 0.025 | 0.1 | 0.8 | 0.3 | check 99.3 / 99.2, b20 0.7 / 0.7 | pass |

Reading it: on GTO Wizard's own trees Theta matches GTO Wizard to 0.003-0.014 % of the pot on the rivers (25-100
times inside GTO Wizard's accuracy) and 0.22 % on the exact K72 turn. The BB checks most turns 97-100 % of the time,
so the turn root says little there; the BTN's node after the check (graded like the root from GTO Wizard's saved
turn-street frequencies, new in compare_gtow.js `freq_at`) carries the signal: largest action gaps 0.8-5.8 points
with the preset. Not covered yet: flop roots (GTO Wizard's six c-bet sizes make Theta's flop tree 39-77 GB), 20bb,
3-bet pots, preflop (Theta's 8-max preflop is Monte Carlo with a postflop model: a different game by design).

## Part 2: the `gtow_library` tree preset

`"tree_preset": "gtow_library"` (postflop_solve; `crates/theta-study/src/spots/preset.rs`, engine support for rules
by SPR: `RunoutRule::spr` in `crates/theta-postflop/src/tree.rs`; USAGE.md section 9). Opt-in; the default tree is
unchanged.

**The library's sizing pattern** (what the reads show):

- Flop and turn menus are the same on all six flops: flop BB donk b33 / all-in, BTN b20 / b33 / b55 / b83 / b125 /
  all-in, BB raises 33 % / 55 % / all-in, BTN raises all-in; turn BB lead b20 / b50 / all-in, BTN b20 / b33 / b55 /
  b83 / b125 / b200 / all-in, raises 33 % / 55 % / all-in twice, then all-in. The b200 that shows "on some turns only"
  is GTO Wizard's all-in threshold (0.65 of the stack): it is offered after a b20 c-bet (pot 8.5bb, 36.5bb behind:
  b200 is 47 % of the stack) and becomes all-in after a b55 c-bet (pot 12.8bb: 74 %). So a fixed menu plus
  `allin_commit` 0.65 rebuilds every turn street read (71 / 59 decisions, tree diff "same").
- The river is where GTO Wizard picks one size per player and runout from b20 / b33 / b50 / b75 / b100. On the K72
  turn root (26 turn lines x 48 rivers, 966 menus read) the choice follows the **river's starting SPR** more than the
  card: after turn X-X (SPR 4.3) the BB leads b75 or b20 and the BTN bets b51 or b100; as the SPR falls the BB's lead
  grows (b20 at SPR 2-3, b33 / b50 below 1.2) and the BTN's bet shrinks (b100 / b75 down to SPR 1.2, b50 / b75 below,
  all-in only below 0.5). Within a band the card decides between two sizes in a way no simple rank rule reproduces
  (on X-X: BB b20 on 9-Q and A, b75 on 2-6, 8 and K, b100 on 7; the same rank picks different sizes by suit on other
  lines).
- So the preset gives each SPR band GTO Wizard's two most used sizes per player (table in USAGE.md and preset.rs;
  raises 33 % / 75 % / all-in for the BB and 75 % / 75 % / all-in for the BTN at SPR 2+, 33 % / all-in from 1.2 to
  2, all-in below) and lets the solver choose per runout. Coverage (`coverage.sn`): GTO Wizard's size is one of the
  preset's two on 88.6 % of the BB's 483 read river menus and 95.2 % of the BTN's; all six library flops' saved
  rivers (SPR 4.3 or 2.7) are covered for both players.

**How close it gets.** Turn roots (BB to act after flop X, c-bet, call; the turn street is GTO Wizard's own, the
rivers below are the preset's; GTO Wizard's per-runout rivers are known only for K72):

| Turn root | EV gap, preset rivers (% of the pot) | EV gap, saved river everywhere (control) | IP after check, largest gap: preset / control (pts) | BB check: GTOW / preset / control (% of the time) |
|---|---|---|---|---|
| Ks7d2c 4h (exact tree: 0.218 %, 1.5 pts, 81.2 %) | **0.133** | 0.559 | 3.7 / 12.1 | 82.7 / 79.7 / 74.4 |
| Ah9d4c Js | 0.072 | 0.035 | 1.0 / 3.6 | 100.0 / 99.9 / 99.9 |
| Qs8s3s 2d | 0.083 | 0.351 | 4.1 / 0.7 | 97.0 / 97.1 / 95.3 |
| 6d5c4h Kc | 0.021 | 0.132 | 4.0 / 4.8 | 100.0 / 99.5 / 99.7 |
| QsQd5c 8h | 0.085 | 0.334 | 5.8 / 15.3 | 100.0 / 99.9 / 99.8 |
| Th9h6c 2d | 0.025 | 0.128 | 0.8 / 0.4 | 99.3 / 99.2 / 99.3 |
| mean | **0.070** | 0.257 | 3.2 / 6.2 | |

On K72 the BTN after the check: GTO Wizard check 56.5 / b125 20.1 / b200 11.8 % of the time; exact tree 56.6 / 21.2 /
11.7; preset 56.1 / 23.8 / 9.9; saved river menu 52.3 / 32.2 / 3.8.

The river roots solved on the preset instead of GTO Wizard's one size (`river_preset.sn`, `river_preset.json`): EV
gaps 0.003-0.47 % of the pot (largest Qs8s3s2d7h, 0.47 %: the BB's extra b20 lead is worth 0.04bb to it), the
richer menu itself, not an error: with two sizes the solver splits GTO Wizard's single bet between them.

| River root | SPR | GTO Wizard (its one size as R<bet in bb>; % of the time) | Theta on the preset | BB EV GTOW / Theta (bb) | EV gap (% pot) |
|---|---|---|---|---|---|
| Ks7d2c4h9s | 4.29 | X 49.4 R1.7 35.4 R36.5 15.2 | X 46.3 b20 26.3 b75 21.6 all-in 5.8 | 4.853 / 4.862 | 0.102 |
| Ah9d4cJs2h | 4.29 | X 55.4 R6.4 30.8 R36.5 13.8 | X 41.9 b20 21.2 b75 28.2 all-in 8.7 | 5.310 / 5.302 | 0.100 |
| Qs8s3s2d7h | 4.29 | X 48.9 R6.4 48.9 R36.5 2.2 | X 33.6 b20 27.3 b75 37.4 all-in 1.7 | 5.298 / 5.337 | 0.468 |
| 6d5c4hKc9d | 2.68 | X 45.3 R2.6 29.9 R34.35 24.8 | X 44.7 b20 30.4 b50 0.1 all-in 24.7 | 7.659 / 7.660 | 0.003 |
| QsQd5c8h2d | 4.29 | X 55.9 R1.7 36.8 R36.5 7.3 | X 51.1 b20 25.8 b75 20.4 all-in 2.7 | 3.891 / 3.906 | 0.172 |
| Th9h6c2d3s | 2.68 | X 8.0 R2.6 61.5 R34.35 30.5 | X 8.3 b20 47.5 b50 15.2 all-in 29.1 | 9.844 / 9.855 | 0.086 |

Verdict: on the turn roots the preset lands within GTO Wizard's 0.3 % accuracy on every board (0.02-0.13 % of the
pot, against 0.03-0.56 % with the saved river menu everywhere), and on K72, the only board whose exact tree is known,
its EV is closer than the exact tree's (0.13 % vs 0.22 %) while its root mix is 1.5 points further (BB checks 79.7 %
vs 81.2 %, GTO Wizard 82.7 %): the extra river size lets the BB's equal-EV lead mix drift on a ridge that costs
0.013 % of the pot. It is not GTO Wizard's tree (two sizes where GTO Wizard has one), so where the exact per-runout
tree can be read, read it; where it cannot (any board GTO Wizard has not been crawled on), the preset is the closest
Theta tree measured. Limits: derived at 40bb SRP BTN vs BB only (the 20bb and 3-bet-pot reads were stopped by the
429), heads-up only, and the flop roots were not solved (GTO Wizard's six c-bet sizes need 39-77 GB in Theta's flop
tree; `--estimate`).


## Files and reproduce

- `suite_full.txt`: the suite's table (tier full). Per-check `compare_gtow.txt` / `.json` are written under `--out`
  by every run (not kept here: they are rebuilt in about 15 minutes).
- `river_preset.sn` / `river_preset.json`: the six river roots on the preset's menus.
- `coverage.sn`: how often the preset's two sizes per band include the size GTO Wizard read (K72 menus).

      scripts/gtow_suite.sh --theta ~/Code/.theta-target-gtowsuite/fast-test/theta --tier full --out results/gtow_suite_2026-12-20/run_full
