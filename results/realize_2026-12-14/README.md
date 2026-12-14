# theta with exact postflop values at the flop (equity realization): 8-max 20bb ChipEV (2026-12-14)

Stream W7 ("realize"). Question: does valuing the flop with exact heads-up postflop solves, instead of the
1024/256/256 bucket abstraction with "basic" bet rules, move theta's blinds toward Octopi and GTO Wizard without
breaking the opens?

**Short answer: not yet.** The model works as designed (tests below), but with the settings that fit tonight's time
budget (8 flops per spot, a small postflop tree, 2 rounds) it moves the blinds the wrong way: the BB defends much
less (44-55 % instead of theta-basic's 61-67 % and Octopi's 66-69 %) and jams more, and the opens drop 1-4 points.
Details and the likely causes are below; the option stays experimental (docs say so).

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

RESULTS_TABLE

Gap = per spot the mean |frequency difference| over its actions, weighted by how often the spot is reached
(`summary.js`; on the 12-14 run this weighting gives 1.43, the 12-14 README's 1.54 used another weighting).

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
   calls 92o and folds T8o vs the CO). Run b (25 flops, one round) measures how much of the gap this is.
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

Realization run: 69 min wall on 11 cores (31,569 s CPU), peak 4.4 GB. Tables: round 1 1,103 s (8 ends x 8 flops),
round 2 2,909 s (30 ends x 8 flops: more ends crossed `min_frequency`); sampling 50M check-down deals 31 s per round,
final 100M about 3 min. One flop solve at SPR 3.2 with full ranges: about 13 s wall (two at a time, each on every
core), about 1.1 GB. `max_spots` (default 16) now bounds a round. A repeat run with the same settings reads the
cached tables (`~/.cache/theta/realize/<key>-r<round>.json`) and only samples.

## Files

`*.args.json` (exact arguments), `*.log` (progress, timing), `compare_*.txt/.json` (compare.js), `summary.js`.
The full outputs (`realize20.json` 27 MB etc.) stay local.
