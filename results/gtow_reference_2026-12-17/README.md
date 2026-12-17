# theta vs GTO Wizard: the reference set and the first comparison (2026-12-17, slot a)

Kevin's request (2026-12-17): a reference set of GTO Wizard (GTOW) solutions with per-hand EV, EQ and EQR, saved so
theta can be tested against it now and later, the way the Octopi data was used (`results/octopi20_2026-12-14/`).
Library solutions only (Kevin, the same day): no custom solve was run. Data and definitions: `fixtures/gtow/README.md`.
Tool: `scripts/compare_gtow.js`. Output: `compare_gtow.txt` / `.json` (rivers and push/fold), `compare_gtow_turn.txt` /
`.json` (two turns).

## What was collected (569 GTOW reads, library mode, no HTTP 429, about 15 minutes)

| Fixture | Structure (theta's terms) | Spots |
|---|---|---|
| `preflop_lib_8max_20bb_regular_ante` | GTOW library MTTGeneral 20.125: stacks 20.125, ante 0.125 `regular`, from the stack | 19 |
| `preflop_lib_8max_40bb_regular_ante` | library 40.125, same structure | 18 |
| `preflop_custom_8max_20bb_bb_ante`, `..._40bb_bb_ante` | **custom** trees (2026-12-07/08; the library has no BB ante): stacks 20 / 40, ante 1 `bb_blind_first`, from the stack | 18 each |
| `pushfold_lib_hu_5.125bb` | heads-up library 5.125: SB fold / jam, BB vs the jam; ante 0.125 `regular` | 2 |
| `postflop_lib_8max_40bb_btn_bb_<flop>` x 6 | library 40.125, BTN opens 2.3, BB calls; pot 6.1, 37.7 behind | flop root, IP after check, OOP vs c-bet, turn root, river root + the whole river subtree; turn-street menus |

GTOW's catalog gives the library's accuracy: 0.3% of the pot (8-max), 0.2-0.3% (heads-up); rake none.

## EV, EQ and EQR: GTOW vs theta

- **EV**: GTOW's is the hand's share of the pot (final stack minus the stack behind at the node), preflop and postflop.
  theta's per-hand EV is Pio's (minus the chips put in since the root); pot share = theta EV + I. The tool converts.
- **EQ**: the same definition (equity against the other range at the node); equal to 0.01 points on every river node.
- **EQR**: GTOW = EV / (EQ x P). Where nobody faces a bet P is the pot, as in theta: the river roots agree to
  0.3-1.0 points per combo. **Where a bet is outstanding GTOW uses a different P** (measured exactly on 8 nodes): the
  street's starting pot + the player's chips on this street, + those chips once more for the player facing the bet.
  theta divides by the whole pot. Ks7d2c river, BTN bets 4.3 into 8.5: BB's EQR is 71% in GTOW, 47% in theta (same EV
  2.15 / 2.14bb, same EQ 35.4%). In GTOW's definition theta gives 71% too. Open question for Kevin: switch theta's
  displayed EQR to GTOW's pot rule where a bet is outstanding (the app promises "the GTO Wizard way"), or keep the
  whole pot and say so.
- **Preflop EQR**: **GTOW has none.** Its API sends `hand_eqs` / `hand_eqrs` = 0 at every preflop node (8-max library,
  custom trees, heads-up library, even facing an all-in) and the UI shows "Equity -" and "EQR -"; only EV exists
  preflop. theta's preflop EQR (EV against folding as a share of the pot over EQ x pot: AA 272% at 10bb push/fold,
  226% at 5.125bb here) is theta's own extension with no GTOW counterpart; its EV part matches GTOW exactly (below).

## Ante mapping

GTOW's MTT library has **one ante structure only: 0.125bb from every player** (every MTT library format in the
catalog has `ante_bb` 0.125). Depth `X.125` is the stack before posting, so in theta: `stacks X.125, ante 0.125,
ante_type regular` (from the stack; = "X bb with the ante on top"). Give theta chips, not bb: at 1 chip = 1bb theta
rounds the 0.125 ante to 0.13 (pot 1.76 instead of 1.75); the tool uses 1bb = 1000 chips preflop, 100 postflop.
The BB ante (1bb, only the BB, from its stack) exists only in our custom trees: theta `ante 1, bb_blind_first`
(= `bb_ante_first` at these stacks). GTOW's order for a BB short of blind + ante is **not verified** (it needs a
custom solve). Octopi's ante on top of the stack: theta's `nash` / `postflop_solve` have no switch (add it to the
stacks by hand; only `theta play` has `ante_mode: on_top`): a gap, noted, not coded.

## First comparison: the cheap spots (theta = main's fast-test build of 2026-12-17 00:55, includes 6e10e5d)

**Heads-up push/fold 5.125bb** (exact enumerated push/fold): tree identical (actions, all-in amounts, pot 1.75 and
6.25). Strategies identical: SB jams 75.87% vs 75.87%, BB calls 67.72% vs 67.72%, per-hand strategy gap 0.00
points; per-hand EV gap 0.0005bb (SB) and 0.0012bb (BB). Range EV: SB 0.6786 vs 0.6784, BB 0.865 vs 0.856 (theta's
range value weights by reach x matchups, GTOW's total_ev by combos).

**Rivers** (theta's `postflop_solve` from GTOW's two ranges at the river root, 1326 combos each, theta to 0.05% of
the pot, 0.1-0.2 s each):

| Flop / river | Tree diff | River root: EV BB / BTN (GTOW = theta) | combo EV gap BB / BTN | combo EQR gap (pts) | Action gap at on-path nodes |
|---|---|---|---|---|---|
| Ks7d2c 4h 9s | 1 node: BB's re-re-raise is 75% in GTOW (32.9bb), theta's one raise list gives 33% (20.3bb) | 4.853 / 3.647 | 0.007 / 0.012bb | 0.4 / 0.5 | max 4.9 points |
| Th9h6c 2d 3s | 1 node: theta offers BB an extra 33% re-raise where GTOW has only all-in | 9.844 / 2.956 | 0.019 / 0.012 | 0.5 / 0.3 | max 16.2 (BTN fold vs call facing the re-raise, 9.8 combos) |
| QsQd5c 8h 2d | 2 nodes: the same kind (25.6bb vs 15.7bb; an extra 50% raise) | 3.891 / 4.609 | 0.005 / 0.005 | 0.4 / 0.3 | max 3.6 |
| 6d5c4h Kc 9d | 1 node: an extra 33% re-raise for BB, as Th9h6c | 7.659 / 5.141 | 0.013 / 0.008 | 0.4 / 0.3 | max 9.9 (the same node, 17.2 combos) |
| Qs8s3s 2d 7h | **same** (12 decisions) | 5.298 / 3.202 | 0.013 / 0.027 | 0.9 / 1.0 | max 4.4 |
| Ah9d4c Js 2h | **same** (14 decisions) | 5.310 / 3.190 | 0.017 / 0.011 | 0.9 / 0.5 | max 6.3 (two re-raise sizes, 40.7 combos) |

- Numbers above were compared with `--force` on the four rivers whose tree differs; nodes at or below the differing
  node are left out automatically (`not compared`). Without `--force` the tool stops at the tree diff, as Kevin asked.
- Ranges' EV and EQ agree to 0.01bb / 0.01 points at every root and to a few hundredths at the nodes below. Per-class
  strategies differ by 2-6 points on average (river mixes are not unique: equal-EV hands can mix differently) while
  the actions' totals agree within 1 point at the busy nodes. The large gaps are at nodes reached by under one combo
  (the tool marks them OFF-PATH: there both solvers' strategies are arbitrary) and at a choice between a re-raise and
  an all-in of nearly equal value.
- Verdict: on identical trees and ranges theta's river solver reproduces GTOW's library to GTOW's own accuracy
  (0.3% of the pot): EVs within 0.01-0.03bb of an 8.5-12.8bb pot, EQ identical, EQR identical in GTOW's definition.

**Turns** (two boards, `--turn`: theta solves the turn root with GTOW's ranges, its turn sizes and, below each turn
line, the saved river's sizes; 74-99 s to 0.16-0.18% of the pot, then about 5 minutes to read 50-70 nodes):

| Turn root | Tree diff (turn street) | BB: check / b20 (% of the time) | EV BB / BTN | combo EV gap BB / BTN | combo EQR gap |
|---|---|---|---|---|---|
| Ks7d2c 4h (after X, b20, call) | 16 nodes: theta adds 33% / 55% re-raises where GTOW's deeper levels have only all-in (or one size), one 21.2 vs 20.5bb size | GTOW 82.7 / 17.3, theta 74.4 / 25.6 | 3.63 / 4.87 vs 3.58 / 4.92 | 0.051 / 0.069bb | 1.3 / 1.6 pts |
| Qs8s3s 2d (after X, b20, call) | 23 nodes, same kind | GTOW 97.0 / 2.2, theta 92.5 / 6.6 | 3.99 / 4.51 vs 3.96 / 4.54 | 0.066 / 0.037bb | 1.9 / 1.4 pts |

The turn trees are not GTOW's (more raise options deep in the street, and GTOW's own river sizes below each turn line
were not read: GTOW chooses them per runout), so these numbers are indicative only: EQ agrees exactly, EV within
0.03-0.07bb of an 8.5bb pot, and BB's small lead moves 5-8 points towards more leading in theta's richer tree.

## Tree differences found (the tool's first step)

- **Raise sizes by raise level.** GTOW's library river uses one size per player per runout and its raises change with
  the level (BB raises 33% first, 75% on the re-re-raise; BTN 50-75%). theta has one raise list per player and street
  for every level, so a tree with both levels can't be built: 4 of 6 rivers differ at one or two deep nodes.
- **Rounding.** GTOW rounds amounts (1.22 -> 1.2, 4.25 -> 4.3); the tool passes GTOW's rounded ratio as theta's % and
  clusters the turn's near-equal raise ratios (32.96 / 33.19 / 35.69%). Within 0.05bb or 2% counts as the same size.
- **Per-runout sizes.** The river size set depends on the runout (BB b20 or b75, BTN b51, b75 or b100), and b200 shows
  on the turn of some boards only. A theta flop solve uses the same % on every runout, so GTOW's flop trees can't be
  reproduced exactly; river and turn roots solved alone can (river) or nearly (turn).
- **Preflop.** GTOW library menus differ by seat and node (40bb: opens 2.3, SB 3.5, 3-bets 6.8 / 6.9 / 8.6 / 9.2, BB
  iso 3.5 / 6 / 10; 20bb: CO and BTN may limp first in). theta can express them only with a tree script (as the Octopi
  tree); and theta's 8-max preflop solver is Monte Carlo with a postflop model, not GTOW's exact postflop, so preflop
  EVs differ by design until exact postflop values feed it.
- Antes: identical once given in chips (above).

## Later (after the refactor; heavy, not started now)

1. **8-max preflop, library 20bb and 40bb** (regular ante): write theta tree scripts that reproduce GTOW's menus on the
   saved lines (`fixtures/gtow/preflop_lib_*`, `tree`), run the tree diff (the tool's preflop branch needs a theta
   solution file and a line mapper), solve with Monte Carlo (100M hands, as the Octopi run) and compare the 19 / 18
   spots per hand (strategy, EV) like `results/octopi20_2026-12-14`.
2. **8-max preflop, BB ante 20 / 40bb** against the custom trees (`preflop_custom_*`): the same with `bb_blind_first`.
3. **Flop roots** of the six boards (exact flop solves, about 1-2 GB each with the isomorphic tree): theta's flop tree
   can't carry GTOW's per-runout river sizes, so expect small tree differences; compare the flop root, IP after
   check and OOP vs the c-bet (1326 combos each are saved).
4. **Turns** of the other four boards (`--turn`: about 75 s to solve and 5 minutes to read 50-70 nodes from the .cfr
   per board).
5. Decide the EQR definition where a bet is outstanding (above).

## Reproduce

    THETA_THREADS=4 node scripts/compare_gtow.js fixtures/gtow/*.json --theta <theta> --out <scratch dir> --force
    THETA_THREADS=4 node scripts/compare_gtow.js fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json --turn ...

The .cfr files the tool writes stay in the scratch folder (the turn ones are 270 MB).
