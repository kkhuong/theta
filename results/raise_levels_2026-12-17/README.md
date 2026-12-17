# Raise sizes by raise level, and GTO Wizard's turn trees rebuilt exactly (2026-12-17, slot b)

Kevin approved per-level raise sizes in postflop trees: GTO Wizard (GTOW) trees use other sizes for the first raise, the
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
(the machine never got quiet: load 35-42 from other agents, so times are indicative only; nodes and memory are exact).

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

## theta vs GTOW on the turn

Pending in this folder's follow-up commit (`compare_gtow.txt` / `.json`): EV, EQ, EQR per class and per range, and
strategy frequencies on the six exact turn trees and rivers.

## Reproduce

    THETA_THREADS=4 node scripts/compare_gtow.js fixtures/gtow/postflop_lib_8max_40bb_btn_bb_*.json --turn --theta <theta> --out <dir>
    node scripts/compare_gtow.js <fixture> --turn --no-river --solve-only --accuracy 0.3 [--old-tree] --theta <theta> --out <dir>
    node scripts/compare_gtow.js <fixture> --flop --no-river --estimate [--old-tree] --theta <theta> --out <dir>
