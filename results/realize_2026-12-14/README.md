# theta with exact postflop values at the flop (equity realization): 8-max 20bb ChipEV (2026-12-14)

Stream W7 ("realize"). Question: does valuing the flop with exact heads-up postflop solves, instead of the
1024/256/256 bucket abstraction with "basic" bet rules, move theta's blinds toward Octopi and GTO Wizard without
breaking the opens?

**Short answer: not yet.** The model works as designed (tests below) and the exact solves give a clear, stable
answer (the BB realizes about 0.67-0.79 of its equity against the opens, the opener 1.15-1.18), but fed back into
the preflop solve with tonight's settings it moves the blinds the wrong way: the BB defends 44-55 % (8 flops, 2
rounds) or 49-64 % (25 flops, 1 round) instead of theta-basic's 61-67 % and Octopi's 66-69 %, the blinds jam more,
and the opens drop 1-7 points. The bucket model stays the default; the option is documented as experimental.

## Setup

Same hand as `results/octopi20_2026-12-14`: Octopi's exact preflop tree as a tree script, 8 players at 20bb,
SB 0.5 / BB 1, **ante 0.125bb from every player, on top of the stack** (Octopi's structure), ChipEV, Monte Carlo,
threads 0 (all cores), compared with `poker-coach/tools/experiments/octopi_match/compare.js` against Octopi's library
(6,051 spots). The tree script's postflop functions are not used: the tree stops at the flop.

| Run | Arguments | Postflop model |
|---|---|---|
| basic | `../octopi20_2026-12-14/octopi20_theta.args.json` | 1024/256/256 buckets, pie's "basic" rules (12-14 run) |
| check-down | `checkdown20.args.json` | `postflop: {"type":"realization","rounds":0}`: every flop checked down (R = 1) |
| realization | `realize20.args.json` | `{"type":"realization","flops":8,"rounds":2,"round_iterations":50000000}`, defaults otherwise: postflop tree flop 33 %, turn 75 %, river check / all-in, all-in the only raise, cap 2; 2 % pot or 60 iterations per solve; floor 0.002 |
| realization b | `realize20b.args.json` | 25 flops, 1 round (tables from the check-down solve's ranges), `max_spots` 7, 40M deals before the tables |

All runs: 100M deals in the final sampling.

## Results (% of the time; Octopi in the last column)

| Spot | basic | check-down | realization (8 flops, 2 rounds) | b (25 flops, 1 round) | Octopi |
|---|---|---|---|---|---|
| UTG open | 16.4 | 12.7 | 15.2 | 12.2 | 17.3 |
| UTG+1 open | 18.6 | 14.1 | 17.1 | 13.9 | 19.5 |
| LJ open | 21.3 | 16.3 | 19.3 | 15.2 | 22.3 |
| HJ open | 25.3 | 18.8 | 22.0 | 19.0 | 25.9 |
| CO open | 30.7 | 23.8 | 28.7 | 24.7 | 31.9 |
| BTN first in: jam / raise | 5.6 / 34.6 | 24.3 / 8.8 | 11.8 / 30.5 | 11.5 / 32.1 | 4.7 / 36.9 |
| SB first in: jam / raise / limp / fold | 12.7 / 19.2 / 52.8 / 15.3 | 20.8 / 0.2 / 79.0 / 0.0 | 24.3 / 12.4 / 39.9 / 23.4 | 26.7 / 4.1 / 45.7 / 23.5 | 11.0 / 20.3 / 53.0 / 15.7 |
| BB vs UTG open: call | 60.7 | 94.7 | 43.9 | 55.1 | 65.7 |
| BB vs UTG+1 open: call | 64.3 | 93.7 | 47.4 | 56.9 | 66.1 |
| BB vs LJ open: call | 64.5 | 93.4 | 46.3 | 62.2 | 67.5 |
| BB vs HJ open: call | 66.6 | 91.6 | 52.4 | 64.0 | 68.6 |
| BB vs CO open: call | 66.4 | 89.4 | 55.4 | 62.6 | 68.6 |
| BB vs BTN open: call | 64.3 | 86.5 | 47.3 | 48.9 | 66.5 |
| SB vs UTG open: call | 13.6 | 50.7 | 15.6 | 23.1 | 12.0 |
| SB vs CO open: call | 11.2 | 38.9 | 13.1 | 16.9 | 6.2 |
| SB vs BTN open: call | 8.3 | 21.9 | 10.9 | 9.1 | 3.9 |
| BB vs SB limp: raise / jam | 30.8 / 11.7 | 10.0 / 32.6 | 19.3 / 21.5 | 27.0 / 13.5 | 33.8 / 9.6 |
| Weighted mean gap to Octopi (points per action) | 1.43 | 6.96 | 3.62 | 5.30 | |

Gap = per spot the mean |frequency difference| over its actions, weighted by how often the spot is reached
(`summary.js`; on the 12-14 run this weighting gives 1.43, the 12-14 README's 1.54 used another weighting).

**Reading:**
- The check-down model (R = 1 everywhere) is far off (BB calls 87-95 %, SB calls 22-51 %, SB limps 79 %), as it
  should be: postflop play is what makes the blinds fold. Every postflop model has to pull it back by about 25-40
  points; the bucket model pulls it back almost exactly to Octopi, the exact-solve tables a bit too far.
- 25 flops instead of 8 (run b) changes the BB vs open tables little (R 0.67-0.75 against 0.71-0.76 in round 1 of
  run a) but makes the BB's calling range smoother and wider (55-64 %). The opens drop more in run b because its
  only round uses tables made from the check-down solve's ranges (BB calling 90 %, many 3-way pots): one round is
  not enough.
- The gap to Octopi: basic 1.43, realization 3.62 (a) and 5.30 (b), check-down 6.96.

## What the exact solves say

Realization R = postflop EV / check-down EV of the range reaching the end (per player, from the solves):

| End (round 2) | pot | SPR | R opener (IP) | R BB (OOP) |
|---|---|---|---|---|
| UTG open, BB calls | 5.5 | 3.2 | 1.18 | 0.66 |
| HJ open, BB calls | 5.5 | 3.2 | 1.18 | 0.68 |
| CO open, BB calls | 5.5 | 3.2 | 1.17 | 0.71 |
| BTN open, BB calls | 5.5 | 3.2 | 1.15 | 0.79 |
| SB limps, BB checks | 3.0 | 6.2 | SB 0.92 | BB 1.08 |
| SB limps, BB raises 2.8, SB calls | 6.6 | 2.6 | SB 1.00 | BB 0.98 |
| CO open, BTN calls | 6.5 | 2.7 | CO 0.94 | BTN 1.07 |

Round 1 (ranges of the check-down solve, BB calling about 90 %): BB 0.71-0.76 against the opens. The BB's
realization fell from round 1 to round 2 as its calling range got capped (it jams its best hands), and the next
round's ranges react to that again: two rounds are not a fixed point.

## Why the BB folds too much here (and what to do next)

1. **Per-class noise.** 8 flops per spot give each of the 169 classes a noisy postflop value (a class's EV moves a
   lot from flop to flop); the preflop solver follows those differences, so the BB's calling range has holes (it
   calls 92o and folds T8o vs the CO). Run b (25 flops, one round) has a smoother, wider BB range (55-64 %) but its single round leaves other gaps.
2. **Rounds do not converge.** Low R -> the BB jams its strong hands and calls with a capped range -> lower R. `damping`
   (new, untested at scale) averages the tables between rounds; more rounds with averaging (fictitious play over
   the tables) is the fix.
3. **The small postflop tree** (one bet size per street, all-in as the only raise) may hurt the player out of
   position. A 4-flop check with fixed ranges: river 75 % instead of check / all-in moved R by 0.002 of the pot; a
   second flop size was not measured.
4. **Three-way pots** (22 % of the flops seen in round 1, 11 % in round 2) take the heads-up "out of position" mean
   table for both players who are not last to act, which penalises the blinds' flats when another player is in.
5. Octopi and GTO Wizard solve the whole game (their own postflop trees); an EQR table from a small tree is a
   coarser model. The basic bucket model was within 1-5 points on the BB already.

## Speed

Run b: 41 min wall (18,773 s CPU), peak 4.4 GB: 7 ends x 25 flops in 2,368 s (about 340 s per end), sampling 28 s.
Check-down run: 63 s for 100M deals (no postflop walk).
Realization run: 69 min wall on 11 cores (31,569 s CPU), peak 4.4 GB. Tables: round 1 1,103 s (8 ends x 8 flops),
round 2 2,909 s (30 ends x 8 flops: more ends crossed `min_frequency`); sampling 50M check-down deals 31 s per round,
final 100M about 3 min. One flop solve at SPR 3.2 with full ranges: about 13 s wall (two at a time, each on every
core), about 1.1 GB. `max_spots` (default 16) now bounds a round. A repeat run with the same settings reads the
cached tables (`~/.cache/theta/realize/<key>-r<round>.json`) and only samples. Measured (`cache_demo.args.json`: 2 ends x
2 flops, 2 rounds, 5M deals): 105 s the first time. **Correction
(2026-12-21):** the 3.5 s given here for the second run was the time of a wrong run: with both rounds' files on disk it
skipped their sampling, so its flop tables did not use the solve's ranges. Now fixed: a second run samples the rounds
and only skips the flop solves, so it takes longer than 3.5 s (not measured again).

## Files

`*.args.json` (exact arguments), `*.log` (progress, timing), `compare_*.txt/.json` (compare.js), `summary.js` and
`table.js` (the tables above), `realization_tables_a/b.json` (the `realization` part of each output: every end, its
source, R, exploitability, time). The full outputs (`realize20.json`, `realize20b.json`, `checkdown20.json`, 27-38 MB)
stay local.

## Tests

- theta-core `mc::realization`: `zero_tables_reproduce_the_check_down` (R = 1 for every hand: the same regrets,
  strategy sums and EV as the check-down model, to the bit, after 30,000 deals of a 4-player 20bb tree);
  `adjustments_are_zero_sum_and_give_each_class_its_delta`.
- theta-realize: `polarized_river_matches_the_known_solution` (nuts/air vs a bluff catcher, pot 10, all-in 10:
  IP's share 0.3, KK +0.5 pot, 76o 0, 33 -0.1, as in the closed form), `no_bets_is_the_check_down`,
  `flop_draws_follow_the_weights`.
- `cargo test --release -p theta-core -p theta-realize -p theta-api --no-fail-fast`: 356 passed, 0 failed (one
  run under load had `progress::the_estimate_has_a_limit_that_can_be_moved` fail once and pass on the rerun; it does
  not use the realization model).

## Next steps

1. More rounds with averaged tables (`damping`, or 1/r averaging) until the BB's range and its tables stop moving;
   check the fixed point from both sides (start from the bucket model's ranges too).
2. Smooth the per-class tables (fit R per class from its equity and playability) instead of raw per-class means.
3. A richer postflop tree for the out-of-position player (a check-raise size, two flop bet sizes) and all 44 flops,
   at least for the BB-vs-open ends; measure how R moves.
4. Solve the frequent 3-way pots (theta-multiway on a few flops with a one-size tree) instead of the kind means.
