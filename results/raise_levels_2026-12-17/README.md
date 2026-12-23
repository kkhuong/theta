# Raise sizes by raise level, and GTO Wizard's turn trees rebuilt exactly (2026-12-17, slot b)

The owner approved per-level raise sizes in postflop trees: GTO Wizard (GTOW) trees use other sizes for the first raise, the
re-raise and later raises, so theta could not build GTOW's turn trees and the first comparison
(`results/gtow_reference_2026-12-17/`) ran on cut trees.

## What was built

- **Raises by level** (engine `theta_postflop::tree::StreetSizes::reraise`, `raise_sizes(level)`): level 1 = the first
  raise of the street, 2 = the re-raise, ...; the last level repeats. API / CLI / app: `"raise": "33,55 | a"` (levels
  split by `|`) or `[[33, 55], ["a"]]`; UPI: `set_bet_sizes oop,turn,raise2,a` (theta's extension: Pio's UPI has no
  per-level setting, its trees are `add_line` lists). docs/USAGE.md, docs/reference/solver.md "Postflop trees: raise
  sizes by raise level".
- **GTOW's all-in threshold** (`allin_commit`, engine `TreeConfig::allin_commit` per street): a bet or raise putting in
  at least that share of the chips behind becomes all-in. Found from the data: on the six library turns every size GTOW
  kept puts in at most 63.6 % of the stack behind, every size it dropped at least 65.5 %: GTOW's `allin_threshold` 65.
  The library rivers keep bigger raises (a 90 % re-raise on Ks7d2c), so the comparison leaves the river at 0.
- **No-limit's min-raise**: GTOW enforces it, theta's plain (Pio-style) trees do not; the existing `caps.min_bet` of one
  chip turns it on (BB facing b10.6 raises to 21.2, not 20.46).
- Bug fixed on the way: a `.cfr` of a tree built with `caps` (or exact sizes) did not load back (`postflop_node {file}`
  rebuilt the tree without them). `spots::load_spot` now applies them as the solve did.
- `scripts/compare_gtow.js` derives the raise lists by level, passes the min-raise and `allin_commit` 0.65 (flop and
  turn), saves `.theta`; `--old-tree` gives the trees of the first comparison; `--solve-only` measures a solve.

## Existing configs give the same trees and answers (principle 8)

- Engine: a plain raise list leaves `reraise` empty and the menu reads `raise` at every level as before; `allin_commit`
  0 returns the menu unchanged. Tests `tree::raise_level_tests` (the same list given at every level, or repeated to any
  depth, builds the identical tree, node for node; `allin_commit` 0 or a share no size reaches: identical tree).
- Every golden is unchanged: `golden_api` (all cases), `golden_formats`, `golden_ranges`, theta-pio `golden` (UPI
  byte for byte), `golden_cli` except `ops_json`, which changed only by the schema text (the new `allin_commit`
  argument and the `raise` description): re-recorded deliberately.
- New golden case `postflop_raise_levels`: `"raise": "100 | 50 | a"` gives Raise 100 % at level 1, 50 % at level 2,
  all-in only at level 3; `"100"` and `[[100], [100], [100]]` give identical solves (game value, exploitability,
  iterations, tree, node JSON); `allin_commit {"river": 0.25}` turns the 100 % raise into the all-in.

## GTOW's trees: before and after (tree diff of `compare_gtow.js`, every decision on GTOW's saved lines)

| Flop / street | First comparison (one raise list) | Now |
|---|---|---|
| 6 turns (40bb BTN vs BB SRP, turn root) | 2 compared: 16 and 23 differing decisions | all 6 **same** (44-71 decisions each) |
| 6 rivers | 2 same, 4 differing at 1-2 deep nodes | all 6 **same** (12-16 decisions) |

Structure: GTOW library `MTTGeneral` 40.125, ChipEV, ante 0.125bb from every player (from the stack: 40.125 before
posting), BTN opens 2.3, SB folds, BB calls; pot 6.1bb on the flop; turn pot 8.5 (12.8 on 6d5c4h / Th9h6c), 36.5bb
(34.35) behind. Below each turn line the river uses the saved river's sizes (same % of the pot): GTOW picks river sizes
per runout, which no fixed menu can reproduce, so the turn trees are exact on the turn street and approximate below.

## Size and speed of the GTOW-exact turn trees vs the old cut trees

Turn root solved from GTOW's ranges to 0.3 % of the pot, release build, 11 threads, under `scripts/bench.sh lock`
(`bench.sh lock --quiet` gave up after 2400 s at load 43; the run then held the lock without the quiet wait, at load 35-42 from other agents' builds and tests, so times are indicative only; nodes and memory are exact; raw log `measure.log`).

| Turn | Nodes exact / old | theta's estimate (MB) exact / old | peak RSS (MB) exact / old | iterations, s exact / old |
|---|---|---|---|---|
| Ks7d2c 4h | 39,525 / 50,859 | 186 / 235 | 333 / 401 | 187, 5.6 / 187, 6.7 |
| Qs8s3s 2d | 27,141 / 37,323 | 125 / 167 | 270 / 309 | 333, 8.2 / 283, 14.7 |
| Th9h6c 2d | 21,111 / 27,231 | 87 / 108 | 213 / 222 | 283, 20.4 / 120, 2.3 |
| QsQd5c 8h | 35,781 / 47,835 | 162 / 212 | 303 / 373 | 283, 9.4 / 233, 11.1 |
| 6d5c4h Kc | 21,111 / 27,231 | 93 / 116 | 183 / 245 | 120, 7.1 / 120, 6.8 |
| Ah9d4c Js | 32,472 / 42,219 | 130 / 165 | 221 / 302 | 150, 9.7 / 233, 15.5 |

GTOW's exact trees are 22-27 % smaller than the old cut trees (GTOW re-raises less and converts big raises to all-in).

**Full GTOW-exact flop tree** (Ks7d2c, GTOW's flop sizes, the turn street's sizes per level and the saved river's,
`allin_commit` flop and turn 0.65; `compare_gtow.js --flop --estimate`): 14.5 million nodes, **80.1 GB** (42.6 GB with
16-bit storage), isomorphic build; the old cut tree 18.8 M nodes, 102 GB. This Mac has 18 GB: the exact flop tree is
4.4x over (2.3x with 16-bit storage). Deeper flop raise levels are not in the fixture (only the flop root, IP after the
check and OOP vs the c-bet were read), so the flop's re-raise sizes repeat its first raise sizes. `--light` (one size a
street plus all-in) is 11.7 GB (6.2 GB 16-bit).

## theta vs GTOW on the turn (exact trees)

`compare_gtow.js --turn` on all six fixtures (`compare_gtow.txt` / `.json` here): theta (main after the merge, 4020664, fast-test build,
`THETA_THREADS=4`; the branch's release build gave the same numbers, only the times differ) solves the turn root from GTOW's two ranges (1326 combos each) on the GTOW-exact turn tree
(raises by level, min-raise, `allin_commit` turn 0.65; river below: the saved river's sizes) to 0.2 % of the pot, and
the river root to 0.05 %. Every tree diff is empty, so every number below is compared (no `--force`). EV is GTOW's
pot-share convention, EQR GTOW's (theta's `eqr_pot`, same P; the EQR check passes on 12,901 range totals and combos).
GTOW library accuracy: 0.3 % of the pot.

**Turn roots** (BB to act after X, BTN b20 (b30 on 6d5c4h / Th9h6c), BB call; pot 8.5bb, 12.8bb on 6d5c4h / Th9h6c):

| Turn | theta solve | BB: check / small lead / big lead, % of the time (GTOW vs theta) | mean class strategy gap | EV BB / BTN, bb (GTOW vs theta) | EQ BB % | EQR BB / BTN % (GTOW vs theta) | class gaps EV (bb) / EQR (pts) BB, BTN |
|---|---|---|---|---|---|---|---|
| Ks7d2c 4h | 333 it, 0.169 % | 82.7 / 17.3 / 0.0 vs 75.4 / 24.6 / 0.1 | 9.5 pts | 3.63 / 4.87 vs 3.58 / 4.92 | 51.1 = 51.1 | 83.5 / 117.2 vs 82.5 / 118.3 | 0.050 / 1.3, 0.068 / 1.5 |
| Qs8s3s 2d | 433 it, 0.154 % | 97.0 / 2.2 / 0.8 vs 93.5 / 5.8 / 0.8 | 3.9 | 3.99 / 4.51 vs 3.96 / 4.54 | 53.7 = 53.7 | 87.5 / 114.5 vs 86.9 / 115.2 | 0.051 / 1.5, 0.035 / 0.9 |
| Th9h6c 2d | 283 it, 0.181 % | 99.3 / 0.7 / 0.0 vs 97.5 / 2.1 / 0.4 | 1.8 | 4.88 / 7.92 vs 4.86 / 7.94 | 52.6 = 52.6 | 72.4 / 130.7 vs 72.2 / 130.9 | 0.087 / 1.7, 0.058 / 1.3 |
| QsQd5c 8h | 383 it, 0.164 % | 100.0 / 0.0 / 0.0 vs 99.5 / 0.3 / 0.2 | 0.5 | 2.98 / 5.52 vs 2.96 / 5.54 | 46.3 vs 46.2 | 75.9 / 120.7 vs 75.2 / 121.3 | 0.060 / 1.4, 0.173 / 5.0 |
| 6d5c4h Kc | 150 it, 0.174 % | 100.0 / 0.0 / 0.0 vs 99.1 / 0.5 / 0.4 | 0.9 | 5.25 / 7.55 vs 5.23 / 7.57 | 49.6 = 49.6 | 82.6 / 117.1 vs 82.4 / 117.3 | 0.041 / 0.7, 0.043 / 0.7 |
| Ah9d4c Js | 187 it, 0.177 % | 100.0 / 0.0 / 0.0 vs 99.6 / 0.3 / 0.0 | 0.4 | 3.06 / 5.44 vs 3.05 / 5.45 | 48.5 = 48.5 | 74.2 / 124.2 vs 74.1 / 124.3 | 0.021 / 0.7, 0.047 / 1.6 |

**River roots** (same trees as GTOW on all six now; before, four differed):

| River | EV BB / BTN (GTOW = theta) | class EV gap BB / BTN | class EQR gap (pts) | mean class strategy gap |
|---|---|---|---|---|
| Ks7d2c 4h 9s | 4.85 / 3.65 | 0.004 / 0.010 | 0.2 / 0.4 | 2.6 |
| Qs8s3s 2d 7h | 5.30 / 3.20 | 0.012 / 0.025 | 0.8 / 0.9 | 2.7 |
| Th9h6c 2d 3s | 9.84 / 2.96 | 0.021 / 0.011 | 0.6 / 0.2 | 3.5 |
| QsQd5c 8h 2d | 3.89 / 4.61 | 0.005 / 0.004 | 0.3 / 0.1 | 3.2 |
| 6d5c4h Kc 9d | 7.66 / 5.14 | 0.008 / 0.007 | 0.3 / 0.2 | 3.5 |
| Ah9d4c Js 2h | 5.31 / 3.19 | 0.015 / 0.009 | 0.8 / 0.4 | 2.2 |

Reading it:
- EQ is identical everywhere (same ranges, same board). Range EVs agree within 0.01-0.05bb of an 8.5-12.8bb pot and
  range EQRs within 0.2-1.1 points: inside GTOW's 0.3 % accuracy plus theta's 0.2 %.
- On the exact trees the per-class turn gaps are small on five boards (0.4-3.9 points). Ks7d2c keeps a 9.5-point
  mean gap: BB leads b20 24.6 % of the time in theta vs 17.3 % in GTOW with the EVs within 0.05bb, the same
  near-indifference as in the first comparison (the lead and the check are worth the same to the range there).
  QsQd5c's BTN class EQR gap (5.0 points) sits at classes with little weight (class EV gap 0.17bb).
- Compared with the cut trees of the first comparison (`results/gtow_reference_2026-12-17/`), the turn EVs moved by
  under 0.01bb on Ks7d2c and Qs8s3s and the BB leads moved toward GTOW (Qs8s3s 6.6 -> 5.8 %); the rest of the gap is
  below the river (GTOW's per-runout river sizes, which no fixed menu reproduces).

## Reproduce

    THETA_THREADS=4 node scripts/compare_gtow.js fixtures/gtow/postflop_lib_8max_40bb_btn_bb_*.json --turn --theta <theta> --out <dir>
    node scripts/compare_gtow.js <fixture> --turn --no-river --solve-only --accuracy 0.3 [--old-tree] --theta <theta> --out <dir>
    node scripts/compare_gtow.js <fixture> --flop --no-river --estimate [--old-tree] --theta <theta> --out <dir>
