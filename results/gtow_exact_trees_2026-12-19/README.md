# GTO Wizard's exact trees: per-runout river menus on the Ks7d2c4h turn root (2026-12-19, slot d)

Kevin: "get trees as close to GTOW as possible. Let's close the gap." `results/k72_gtow_gap_2026-12-19/` found that
theta's BB checks the Ks7d2c4h turn root 75.3 % of the time against GTOW's 82.7 % because GTOW picks its river bet
sizes per runout and theta used the one saved river's menu everywhere. This folder reads GTOW's per-runout menus,
adds menus by runout and line to theta (`runout_bets`), rebuilds GTOW's tree and solves it.

**Result.** theta's tree now matches every one of the 1,250 GTOW decisions read (turn street and rivers: same
actions, same amounts to the chip); with one river menu it differed at 743 of 1,110. On it theta's BB checks
**80.9 %** of the time (was 75.2 %, GTOW 82.7 %), EVs **3.609 / 4.891bb** (was 3.581 / 4.919, GTOW 3.628 / 4.872):
the EV gap fell from 0.55 % to **0.22 % of the pot**, inside GTOW's own 0.3 % accuracy target, and the mean per-class
gap from 9.2 to 4.7 points. It did not reach 0.05 % of the pot: the rest is GTOW's accuracy and the raise sizes not
read (below).

## Spot (exact inputs)

- GTOW library `MTTGeneral` 8-max 40.125bb, ChipEV, no rake. **Ante 0.125bb from every player, taken from the stack**
  (1bb dead). UTG-CO fold, BTN opens to 2.3bb, SB folds, BB calls; flop Ks7d2c: BB checks, BTN b20 (1.2bb), BB
  calls; turn 4h: pot 8.5bb, 36.5bb behind, BB (OOP) to act. theta: 1bb = 100 chips, pot 850, stack 3650.
- Request: `results/compact_river_2026-12-19/spots.json` `"turn"` (GTOW's turn-root ranges, turn street, cap 4,
  `caps.min_bet` 1, `allin_commit` 0.65 on the turn) with `spot.sn`'s changes: `runout_bets` =
  `fixtures/gtow/k72_exact/runout_bets_turn.json` (1,248 rules), turn raises 33 / 55 % with `chip_unit: 5` (below).

## Part 1: what was read from GTOW

Library reads (`poker/solution` v1, Kevin's session, Claude in Chrome, one tab; no runs, no settings touched), 3 at a
time: **1,370 reads, 1,269 nodes**, then GTOW answered HTTP 429 (90 times, in the X-X raise-node pass) and the crawl
stopped there; nothing was read after it. Files in `fixtures/gtow/k72_exact/` (README there and in `fixtures/gtow/`):

| Part | Nodes |
|---|---|
| Turn street from the turn root (BFS over actions GTOW plays) | 46 decisions; 26 turn lines reach the river |
| River root (BB) and BTN after a check, every river card, the 9 most played turn lines (X-X, R1.7-C, X-R10.6-C, R1.7-R8.25-C, X-R17-C, X-R7.05-C, X-R2.8-C, X-R4.7-C, X-R1.7-C: 99.5 % of the reach that gets to the river) | 819 |
| The same for the other 17 lines on 3 rivers (9s, Ah, 5c), and every river decision below the 9 lines on those 3 | 287 |
| X-X: the first raise node on 28 rivers | 28 (then 429) |
| Not read | the flop (root, IP node, turns per card): the crawl stopped first |

Per node: actor, every action (code, bb, % of the pot, frequency), both players' EV / EQ / EQR / combos, hand classes
per action (made hands, draws, equity buckets and bands); the turn root also per combo. Study files for Kevin:
`fixtures/gtow/k72_study_turn.json` (46 nodes), `fixtures/gtow/k72_study_river.json` (1,223 nodes).

What GTOW's tree does (`menus_turn.json`): **one bet size per player per runout and turn line**, from {20, 33, 50,
75, 100} % of the pot, and the first raise varies by runout too (BTN 33 / 50 / 75 %). After turn X-X the sizes go by
the river's rank only:

| River | BB lead | BTN bet after a check |
|---|---|---|
| 9, T, J, Q | b20 | b51 |
| A | b20 | b100 |
| 4, 5, 8 | b75 | b51 |
| 2, 3, 6, K | b75 | b100 |
| 7 | b100 | b100 |

Other lines pick other sizes on the same river (9s: BB b20 after X-X and R1.7-C, b33 after X-R10.6-C and R1.7-R8.25-C).
Raises: BB 33 % first, 75 % on the re-raise; BTN 33-75 % first; then all-in. GTOW computes raises as exact % and
rounds to 0.05bb (X-R2.8: 2.8 + 0.33 x 14.1 = 7.453 -> 7.45).

## Part 2: theta

- `TreeConfig::runout` / `postflop_solve` `runout_bets`: rules by street, runout cards and line (docs/USAGE.md,
  docs/reference/solver.md "Postflop trees: menus by runout and line"). `chip_unit` (new API option): with 5 chips
  and the exact 33 / 55 % the turn raises match GTOW to the chip (the fitted 33.19 % missed 8 nodes by up to 0.07bb).
- Converter: `scripts/gtow_runout_spot.sn` (crawl -> rules + per-runout menu table). Each size is marked `read`
  (GTOW's node), `line` (the line's most common size on the rivers read) or `rule` (fallback: BTN's first raise 33 %
  facing a pot-size lead else 75 %, BB's first raise 33 %, re-raise 75 % on X-X, all-in after a turn bet). 966 bet
  menus and 117 raise menus are read; on X-X the BTN's first raise is read on 31 of 48 rivers and the BB's on 3, and
  most raise nodes of the other lines are fallbacks.
- Safety: rules that repeat the fixed menus solve bit for bit like no rules, in the engine (`tests/runout_menus.rs`,
  every regret and sum, turn and flop roots) and end to end (`diff_uniform` = `diff_false`: every number of 1,110
  nodes, the root, EVs, exploitability). The tree built from the fixture diffs to zero against all 1,250 GTOW nodes
  (`run.sn`, every run's `menu_diffs`).

## Part 3: re-compare (`run.sn`, `table.sn`)

theta DCFR, f32, fast-test build, `THETA_THREADS` 4-8, other agents' builds running (times are not measurements).

| run | river menus | exploitability % pot | BB check / b20, % of the time | EV BB / BTN bb | EV gap BB, % of the pot | mean class gap (pts) | GTOW nodes compared / menu diffs | river roots after X-X: BB EV gap bb, BB combos gap |
|---|---|---|---|---|---|---|---|---|
| GTOW library | per runout | 0.3 (target) | 82.7 / 17.3 | 3.628 / 4.872 | - | - | - | - |
| control_002 | the 9s river's on every river | 0.019 | 75.2 / 24.8 | 3.581 / 4.919 | -0.55 | 9.2 | 1110 / 743 | -0.100, -21.6 |
| exact_005 | GTOW per runout (rules) | 0.048 | 80.3 / 19.7 | 3.609 / 4.891 | -0.22 | 4.9 | 1250 / 0 | -0.037, -6.7 |
| exact_002 | GTOW per runout (rules) | 0.019 | 80.8 / 19.2 | 3.609 / 4.891 | -0.22 | 4.8 | 1250 / 0 | -0.031, -5.2 |
| **exact_001** | GTOW per runout (rules) | 0.010 | **80.9 / 19.1** | **3.609 / 4.891** | **-0.22** | **4.7** | 1250 / 0 | -0.028, -4.9 |
| bb75_005 | rules, unread BB first raise 75 % | 0.048 | 81.0 / 19.0 | 3.610 / 4.890 | -0.22 | 4.6 | 1250 / 0 | -0.026, -4.9 |
| btn33_005 | rules, unread BTN first raise 33 % | 0.047 | 79.6 / 20.4 | 3.611 / 4.889 | -0.20 | 5.2 | 1250 / 0 | -0.030, -8.6 |
| diff_false (300 iterations) | the 9s river's on every river | 0.107 | 74.2 / 25.8 | 3.581 / 4.919 | -0.56 | 10.3 | 1110 / 743 | -0.091, -24.5 |
| diff_uniform (300 iterations) | rules repeating the 9s menu | 0.107 | 74.2 / 25.8 | 3.581 / 4.919 | -0.56 | 10.3 | 1110 / 743 | -0.091, -24.5 |

Turn nodes (exact_002 vs GTOW, % of the time): BTN after the check: check 56.5 / 56.4, b20 0.1 / 0.9, b33 4.4 / 1.9,
b55 0.5 / 1.9, b83 3.6 / 7.0, b125 24.6 / 20.1, b200 10.3 / 11.9; BTN vs the b20 lead: fold 16.0 / 15.2, call 47.3 /
48.3, raise b55 36.7 / 36.5. River nodes: mean largest action gap 0.8-2 points on X-X, 1-6 on the other main lines
(`raw/exact_002.json` `nodes`).

## Remaining gap and its causes

1. **GTOW's own accuracy.** theta's EVs do not move from 0.05 % to 0.01 % (3.609 at every depth) and no tree variant
   moves them more than 0.002bb, while GTOW's library is solved to 0.3 % of the pot (2.5 chips here); the 0.019bb
   (0.22 %) EV gap is inside it. The check / b20 mix sits on the flat ridge `k72_gtow_gap` measured (GTOW's root cost
   0.005bb in theta's old tree). On this tree it is flatter still (`lock.sn`, `raw/lock.json`, 0.02 %): locking the
   BB's turn root to GTOW's per-combo strategy (check 82.7 %) and solving the rest costs the BB 0.117 chips, the
   control (theta's own root locked) 0.009: **GTOW's mix costs 0.001bb (0.013 % of the pot)**. The two mixes are equally
   good to within 0.02 % of the pot, so which one a solver lands on is decided by convergence noise. A 0.05 %-of-the-pot
   match needs GTOW solved deeper than its library is.
2. **Raise sizes not read.** The BTN's first river raise moves the root by 1.2 points (79.6 vs 80.8 when the
   fallback is 33 % instead of 75 %); the BB's by 0.2. GTOW's raise sizes are per runout, so only reading them
   closes this: about 65 reads for X-X's first raises (17 BTN, 45 BB), a few hundred for every raise level of the 9 main
   lines (one read per node).
3. **Lines read on 3 rivers only** (17 lines, 0.5 % of the river reach): their other rivers use each line's most common
   sizes.
4. Rounding: none left on the nodes read (5-chip rounding = GTOW's 0.05bb).

## Open

- The flop (Ks7d2c root, per-turn-card turn menus after each flop line, then rivers) was not read: the crawl stopped
  at GTOW's rate limit before it. Turn rules (`"street": "turn"`) are ready for it. Reading it in full is about 48 x
  2 reads per flop line plus the rivers below; the 6 other library flops likewise.
- The unread raise nodes (cause 2), when GTOW allows reads again.

## Files and reproduce

- `spot.sn` (the request), `run.sn` (one solve over theta-website's MCP stdio, `mcp.sn`, then every GTOW node read
  compared: menus and frequencies; `raw/NAME.json`), `table.sn` (the table), `lock.sn` (price of GTOW's root on this
  tree, `raw/lock.json`; 45 minutes per lock under load: the locked re-solve runs to 20,000 iterations).

      W=~/Code/.theta-target-d/fast-test/theta-website
      snake run.sn $W exact_001 '{"accuracy": 0.01, "storage": "f32"}'
      snake run.sn $W control_002 '{"runout": false, "accuracy": 0.02, "storage": "f32"}'
      snake run.sn $W diff_uniform '{"runout": "uniform", "accuracy": 0, "max_iterations": 300, "storage": "f32"}'
      snake run.sn $W btn33_005 '{"runout": "btn33", "accuracy": 0.05, "storage": "f32"}'
      snake ../../scripts/gtow_runout_spot.sn ../../fixtures/gtow/k72_exact/raw_crawl_2026-12-19.json Ks7d2c4h X-R1.2-C 100 \
          ../../fixtures/gtow/k72_exact/runout_bets_turn.json ../../fixtures/gtow/k72_exact/menus_turn.json
