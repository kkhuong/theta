# Ks7d2c4h turn root: why theta's BB checks 75 % and GTO Wizard's 82.7 % (2026-12-19, slot d)

`results/exp_6bit_2026-12-19` (branch theta-exp-6bit) found that on GTO Wizard's (GTOW) Ks7d2c4h turn root theta's BB
checks 74-76 % of the time against GTOW's 82.7 %, in every storage (f32 included, 0.098 % of the pot), with range EVs
close (theta 3.58 / 4.92bb, GTOW 3.63 / 4.87bb). This folder finds the cause.

**Verdict: not a theta bug. The tree below the turn is not GTOW's.** GTOW's library picks one river bet size per
player per runout (BB b20 or b75, BTN b51 / b75 / b100 across the saved boards), and only one river's menu was ever
read for this flop (9s after turn X-X: BB b20, BTN b51). Every theta turn solve so far used that one river's menu on all
48 rivers and every turn line. The BB's river lead size alone moves the turn-root check from 75.3 % to 85.5 %. With
both sizes offered on every river the solve lands on GTOW: check 82.1 % (GTOW 82.7 %), EVs 3.615 / 4.885bb (GTOW 3.628 /
4.872), and the river root after turn X-X matches GTOW's ranges (BB 233.7 vs 235.4 combos, BTN 187.7 vs 186.8). On one
and the same tree, theta (DCFR), theta's Pio-emulated `pio_cfr` and b-inary's postflop-solver agree to 0.3 points.

## Spot (exact inputs)

- GTOW library `MTTGeneral` 8-max 40.125bb, ChipEV, no rake. **Ante 0.125bb from every player, taken from the stack**
  (40.125 before posting; 1bb dead in the pot). UTG-CO fold, BTN opens to 2.3bb, SB folds, BB calls: flop pot 6.1bb,
  37.7bb behind.
- Flop Ks7d2c: BB checks, BTN bets b20 (1.2bb), BB calls. Turn 4h: pot 8.5bb, 36.5bb behind each, BB (OOP) to act.
- theta request: `results/compact_river_2026-12-19/spots.json` `"turn"` (1bb = 100 chips: pot 850, stack 3650), the
  request every earlier comparison used. `run.sn` adds `storage`, `accuracy`, `algorithm`, river-menu overrides.

## Step 1: inputs diffed field by field

| Input | GTOW (fixture `fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json`) | theta request | Same? |
|---|---|---|---|
| Pot, stacks | 8.5bb, 36.5bb behind each (6.1 + 2 x 1.2; 40.125 - 0.125 - 2.3 - 1.2) | 850 / 3650 chips | yes |
| Ante | 0.125bb x 8 from the stack, in the pot | in the pot (postflop) | yes |
| Rake | none (`rake: null`) | none | yes |
| BB turn-root range | 1326 combos, 297.12 combos total | identical (max difference 0), no combo holding Ks 7d 2c 4h | yes |
| BTN turn-root range | 343.32 combos | identical (max difference 0) | yes |
| Turn street (leads b20 / b50 / all-in; BTN b20 / b33 / b55 / b83 / b125 / b200 / all-in; raises 33 % / 55 % / all-in, then 33 % / 55 % / all-in, then all-in only; min-raise; sizes putting in 65 %+ of the stack become all-in) | 75 saved decisions (turn street + the 9s river) | `treediff.sn` on the rebuilt tree: all match except 8 nodes where GTOW's 0.05bb rounding cascades (BB raises to 7.45 vs 7.48, BTN re-raises to 15.15 vs 15.22): at most 0.07bb | yes (rounding only) |
| River after turn X-X on 9s | BB b20 / all-in, BTN b51 / all-in, raise levels | same | yes |
| **River on the other 47 cards and after every turn bet** | **chosen by GTOW per runout; never read** | the 9s menu on every river and every line | **unknown, and it matters** |

## Step 2-3: same tree, three solvers, deeper convergence

| Solver (same tree) | Exploitability | BB check / b20 / b50, % of the time | EV BB / BTN (bb) | BTN after the check: check / b125 |
|---|---|---|---|---|
| theta DCFR, f32 | 0.019 % | 75.3 / 24.7 / 0.0 | 3.581 / 4.919 | 52.3 / 37.5 |
| theta `pio_cfr` (hiros-derived Pio emulation) | 0.047 % | 75.1 / 24.9 / 0.0 | 3.581 / 4.919 | 52.3 / 36.7 |
| postflop-solver (vendor, scratch copy, `pfcheck/`) | 0.020 % | 75.3 / 24.7 / 0.0 | 3.581 / 4.919 | 52.1 / 39.0 |
| GTOW library (per-runout rivers) | 0.3 % (library target) | 82.7 / 17.3 / 0.0 | 3.628 / 4.872 | not saved |

Converging 5x deeper than before (0.098 % -> 0.019 %) changes nothing. postflop-solver's tree is built rule by rule in
`pfcheck/src/main.rs` (per-level raise lists, min-raise, cap 4, `allin_commit` 0.65 on the turn, whole chips) and its
turn street and 9s river are diffed against GTOW's saved tree (`raw/postflop_solver/treediff_base.txt`). So theta solves
this tree correctly; the gap is in the tree.

**Price of GTOW's root in theta's tree** (`lock.sn`, `raw/lock.json`): locking the BB's turn root to GTOW's per-combo
strategy and solving the rest costs the BB 0.48 chips = 0.005bb (0.06 % of the pot); the control (theta's own root
locked) moves it +0.03 chips. The check / b20 mix sits on a flat EV ridge: GTOW's 0.3 % accuracy target is 2.5 chips,
5x more than what separates the two mixes. Mixes this flat follow whatever the river tree rewards.

## Step 3: what below the turn moves the mix (`run.sn`, theta DCFR, f32, about 0.05 %)

| River menus on every river (BB bet / BTN bet; raises unchanged) | BB check / b20, % of the time | EV BB / BTN (bb) | mean class gap to GTOW (points) |
|---|---|---|---|
| 20,a / 50.59,a (the saved 9s menu, as before) | 75.3 / 24.7 | 3.581 / 4.919 | 9.1 |
| 20,a / 75,a | 77.2 / 22.8 | 3.578 / 4.922 | 8.0 |
| 20,a / 100,a | 77.2 / 22.8 | 3.584 / 4.916 | 7.9 |
| 75,a / 50.59,a | 85.5 / 14.5 | 3.608 / 4.892 | 6.2 |
| 75,a / 100,a | 87.0 / 13.0 | 3.594 / 4.906 | 6.6 |
| **20,75,a / 50.59,75,100,a** (both sizes GTOW uses) | **82.1 / 17.9** | **3.615 / 4.885** | **4.6** |
| GTOW | 82.7 / 17.3 | 3.628 / 4.872 | - |

postflop-solver on the both-sizes tree: 82.4 / 17.6, EV 3.615 / 4.885 (`raw/postflop_solver/rich_0.05.txt`).

The hands that move are the BB's thin leads: weak pairs and 7x / 4x offsuit (75o lead 61 % -> 41 % of the time, GTOW
37 %; 76o 54 -> 41, GTOW 30; Q3s 83 -> 38, GTOW 19; 85s 41 -> 17, GTOW 1). When the BB can lead the river big (b75), it
keeps those hands in its check range and leads them less on the turn; with only b20 on the river it has to bet them
now. River root after turn X-X on 9s: theta before BB 214.1 / BTN 172.5 combos (EV 4.74 / 3.76bb), both-sizes 233.7 /
187.7 (4.83 / 3.67), GTOW 235.4 / 186.8 (4.85 / 3.65).

## What changed

- `scripts/compare_gtow.js` `--turn`: the note under the river sizes now says the turn root's frequencies are
  approximate (75-86 % on this spot from the BB's river size alone) and to compare EVs, not exact mixes.
- `fixtures/gtow/README.md` known-differences table: per-runout river sizes make a **turn** root inexact too (the row
  said a turn root solved alone could be exact); the raise-levels row is "Yes" since 2026-12-17.
- No engine change: theta solves the tree it is given correctly.

## Open

- The exact GTOW match needs GTOW's river menu on each of the 48 rivers below each turn line (new GTOW reads: the owner's
  call; not fetched here). theta can then solve it with per-runout menus only through a tree script or per-river locks;
  a fixed menu cannot express it.
- `results/exp_6bit_2026-12-19/README.md` (branch theta-exp-6bit) calls the 7-8-point gap "theta's"; it is the tree's.

## Files and reproduce

- `run.sn` (one theta solve + nodes, `raw/<name>.json`), `table.sn` (the tables above), `lock.sn` (`raw/lock.json`),
  `treediff.sn` (a tree dump vs GTOW's saved tree), `pfcheck/` (postflop-solver cross-check; builds against
  `../../vendor/postflop-solver`, needs `RUSTFLAGS="-A dangerous_implicit_autorefs"` on current rustc), `raw/postflop_solver/`.
- theta: main at the slot's base (fast-test build of `theta`, `THETA_THREADS=3`, `THETA_TUNE=off`); load 15-45 from
  other agents, so times are not measurements.

      snake run.sn THETA base_f32_002 '{"accuracy": 0.02, "storage": "f32"}'
      snake run.sn THETA pio_cfr_005 '{"accuracy": 0.05, "algorithm": "pio_cfr"}'
      snake run.sn THETA riv_rich '{"accuracy": 0.05, "storage": "f32", "river_bets": {"oop": {"bet": "20,75,a", "raise": "32.75,a | 75.08,a | a", "donk": "20,75,a"}, "ip": {"bet": "50.59,75,100,a", "raise": "74.79,a | 74.91,a | a"}}}'
      snake lock.sn THETA 0.05
      pfcheck RANGES 0.02 20000 "20,a" "32.75,a | 75.08,a | a" "50.59,a" "74.79,a | 74.91,a | a"   # RANGES: two lines of 1326 weights (fixture order)
