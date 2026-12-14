# theta with exact postflop values, second attempt: smoothing, averaged rounds, tree and multiway checks (2026-12-14)

Stream W9 ("realize2"), after `results/realize_2026-12-14` (first attempt: BB defends 44-55 % vs Octopi's 66-69 %,
mean gap 3.62 vs the bucket model's 1.43).

**Short answer: better than the first attempt, still not as good as the bucket model; it stays experimental.** With
averaged rounds (6, each on another draw of 8 flops), smoothed tables and the fixed point converging (ends'
frequencies moving 3.5 % of deals in the last round), the mean gap to Octopi went from 3.62 to **2.72** points per
action (**2.66** with 8 rounds; bucket model **1.43**), the opens came back to within 1-2 points of Octopi, and the BB defends **53-60 %**
(first attempt 44-55 %, bucket 61-67 %, Octopi 66-69 %, GTOW 69-75 %). The rest is not noise and not the postflop
tree: the exact postflop values are right (BB realizes 0.717 of its equity against a CO open on all 44 flops; theta's
referee 0.72), richer trees and tighter solves move the BB's share by 0.003 of the pot, and at its own final ranges
theta's BB is within about 2 points of hands of the exact model's best response. Under exact heads-up postflop play,
Octopi's own BB calls lose with about 6 % of hands (bottom offsuit hands, 0.02-0.3bb each), and theta's realization
solution is a different equilibrium: the blinds jam more and flat less, and the SB almost never raises (1 % vs
Octopi's 20 %: the SB-raise / BB-call pot realizes poorly for the SB out of position). Recommendation: keep `basic`
as the default; keep `realization` as an experimental research option with the run-B settings documented.

## Setup

Same hand as `results/octopi20_2026-12-14` and the first attempt: Octopi's exact preflop tree (tree script), 8 players
at 20bb, SB 0.5 / BB 1, **ante 0.125bb from every player, on top of the stack** (Octopi's structure), ChipEV, Monte
Carlo, all cores, 100M deals in the final sampling, compared with
`poker-coach/tools/experiments/octopi_match/compare.js` against Octopi's library (6,051 spots; `post.sh`).

Postflop solves (all runs here): theta-postflop DCFR, 16-bit storage, flop 33 %, turn 75 %, river check / all-in, all-in
the only raise, cap 2, 2 % pot or 60 iterations, floor 0.002 (the defaults), unless a row says otherwise.

## What changed in the code

- `smooth` (0-1): each solved table is shrunk toward a weighted least-squares fit on hand features (equity against the
  opponent's range from theta-core's two-way table, its square and cube, pair, suited, ranks, gap, ace, and their
  interactions with equity). `theta_realize::smooth`, `features`, `equity_vs`.
- `average` (bool): each round's table is the average of all rounds' tables so far, round r weighted r (fictitious
  play over the tables), and each round solves another systematic draw of flops (`flops_for_round`: start offset
  moved by the golden ratio), so the average covers more of the 44 flop classes.
- Convergence report: each round says how far the tables moved (rms per class, share of the pot) and how much the
  flop ends' frequencies moved (% of deals) since the previous round (`realization.rounds[].change`,
  `frequency_moved`).
- `bets.donk`: lead sizes of the player out of position on the turn and river.
- `solve_flops` / `aggregate` / `FlopSolve`: per-flop results (for the noise study), and per-class flop-sample variance
  (`Solved.noise`) and check-down shares (`Solved.checkdown_class`).
- The cache: with `average` or `smooth`, a cached round still samples (the tables use the ranges); `rounds` is not in
  the cache key, so a longer run reuses the earlier rounds' solves.

## 1. Flop-sample noise and smoothing (Octopi's ranges, BB vs CO open)

`examples/smoothcheck.rs` solved the referee spot (Octopi's CO open and BB call ranges from
`results/referee_bb_vs_co_20bb/ranges.json`, pot 5.5bb, 17.875bb behind) on all 44 flop classes with the default
settings (`perflop_octopi_default.json`, 568 s, 2.9 GB peak with two flops at a time), then drew 8, 16 and 25 flops
(by weight, 60 draws) and measured the root mean square error of the per-class table (share of the pot, classes
weighted by combos x (reach + 0.25)) against all 44 (`smoothcheck_octopi_default.txt`):

| Flops | raw BB | smooth 0.5 | 0.75 | 1 (fit only) | raw CO | CO smooth 0.5 |
|---|---|---|---|---|---|---|
| 8 | 0.086 | 0.066 | 0.063 | 0.068 | 0.069 | 0.052 |
| 16 | 0.060 | 0.049 | 0.051 | 0.058 | 0.048 | 0.039 |
| 25 | 0.044 | 0.039 | 0.044 | 0.052 | 0.035 | 0.030 |

- 0.086 of a 5.5bb pot is 0.47bb per class at 8 flops: far more than the margins of the BB's call/fold decisions
  (the first attempt's holes, 92o called and T8o folded, are this noise).
- The fit on hand features leaves 0.044 (BB) / 0.030 (CO) of real per-class structure unexplained, so smoothing
  removes only about a quarter of the error; an empirical-Bayes version (per-class noise from the spread of the
  per-flop values) did no better than a fixed 0.5. More flops (or more rounds with rotated flops) is what really helps.
- The *level* of R also moves with the flop draw: BB's mean R over 12 systematic 8-flop draws 0.684-0.759 (sd 0.025)
  against 0.717 on all 44; 16 flops sd 0.016, 25 flops sd 0.008. The linear average of 4 rotated 8-flop rounds gives
  0.726, of 6 rounds 0.717 (at fixed ranges).

## 2. Postflop tree (the BB's options)

Same spot and ranges, the first flops of the list (the heaviest: high-card boards, where the BB realizes less):

| Tree | flops | R CO | R BB | BB pot share | expl. | memory |
|---|---|---|---|---|---|---|
| default (33 / 75 / check-all-in, all-in raises, cap 2), 2 % or 60 its | 6 | 1.199 | 0.644 | 0.231 | 1.49 % | 1.4 GB per flop |
| default, converged (0.3 %, up to 400 its) | 6 | 1.195 | 0.652 | 0.234 | 0.25 % | 1.2 GB |
| default | 3 | 1.197 | 0.648 | 0.232 | 1.51 % | |
| medium: flop 33 + 75, turn 75, river 75, donk 33, all-in raises, cap 2 | 3 | 1.192 | 0.656 | 0.235 | 1.32 % | 3.1 GB per flop |
| rich: flop 33 + 75, turn 50 + 100, river 50 + 100, raise 60 %, donk 33, cap 3 | - | - | - | - | - | over 7 GB for one flop, killed |

- Converging the solves further moves the BB's share by +0.003 of the pot; a second flop size, river bets and donk
  bets by +0.003. The referee (postflop-solver, 33 / 75 / all-in on every street, donks) found +0.003 for a 3x raise.
  The tree is **not** why the BB defends less: the BB's realization against the CO is about 0.72 on any of these
  trees (all 44 flops, default tree: R BB 0.717, CO 1.172; the referee: 72 % with Octopi's ranges, 74 % with GTOW's).
- So `bets` stays at the default; richer trees cost 2-5x the memory for a change below the flop-sample noise.

## 3. Three-way pots

theta-multiway's estimate (`3way_*_spot.json`; BB / CO / BTN after CO opens and BTN flats, Octopi's ranges, pot
7.5bb, 17.875 behind, Kc9d5h):

| Tree | memory | CPU s per iteration |
|---|---|---|
| flop 33, turn 75, river check / all-in, cap 2 | 5.9 GB (3.2 GB compressed) | 782 |
| flop 50 or all-in, then all-in or check, cap 1 | 1.2 GB | 183 |
| no bets (check-down) | 29 MB | 1.3 |

Even the smallest betting tree needs about 3 CPU-minutes per iteration (hours per flop): exact 3-way flops cannot be
solved inside a preflop run. They keep the fallback (the heads-up tables of the same role and stack-to-pot class).
In the benchmark run A, pots of three or more players are 39 % of the flop-seeing deals in round 1 (check-down ranges:
everyone flats), then 20 %, 12 % and 10 % in rounds 2-4: by the end about a tenth of the flops seen. The fallback treats every player who is not last to act
as out of position; with the heads-up OOP tables' negative mean (about -0.1 of the pot) that is harsh on the blinds
in 3-way pots, but a tenth of the flops seen cannot explain a 10-point gap in the BB's flat calls (those pots are
heads-up). Not measured with a second run (no budget).

## 4. Sanity: R for the BB against a CO open

- theta, all 44 flops, Octopi's ranges: R BB 0.717, CO 1.172 (pot share 0.272 of 0.379 equity). theta's referee
  (postflop-solver, richer tree, 0.5 % pot): 72 % (Octopi's ranges), 74 % (GTOW's). Agreement within 0.01.
- Published: solver studies quote the big blind realizing roughly 70-85 % of its equity out of position (lower for
  weak offsuit hands, higher for suited / connected ones), mostly at 100bb; e.g. a PIO flop example in
  pokercoaching.com's equity article works out to 79 %. No source gives a 20bb BB-vs-CO number; 0.72 at SPR 3.2 is
  at the low end of that range, as expected against a strong opener's range in position.
- Per class (44 flops): AA 2.12, AKo 1.21, KQo 0.93, A5s 0.87, T9s 0.95, 76s 1.22, 54s 1.15, K5o 0.85, Q8o 0.74,
  J7o 0.68, T6s 0.91, 72o 0.56.
- With exact postflop values at Octopi's own ranges, calling beats folding for 78.7 % of the BB's hands (Octopi:
  calls 68.7 %, jams 11.8 %, raises 2.5 %); the calls that lose are bottom offsuit hands by 0.02-0.3bb (63o, 64o, 74o,
  43o, J2o, J4o, Q2o, 65o, 96o), as in the referee. So the exact model's BB should defend a few points less than
  Octopi, not 10-20 points less.
- **Is theta's BB a best response to its own ranges?** The same 44-flop check at run A's final ranges (CO opens
  30.0 %, BB calls 57.1 % and jams 16.1 %; `ranges_runA.json`, `smoothcheck_runA_coVbb.txt`): R BB 0.741, CO 1.166;
  calling beats folding for 75.1 % of the BB's hands, and the BB continues (calls or jams) with 73.2 %; only K2o / K3o
  call at a loss (-0.02bb). So with exact postflop values the run-A solution is nearly self-consistent: the BB's
  folds are what the exact model says, about 2 points of hands too tight. The gap to Octopi is not flop noise any
  more; it is a different equilibrium (the BB jams more and flats less, its flats realize 0.74).

## 5. Benchmark (8-max 20bb, ChipEV, Octopi's tree)

| Run | Arguments | Postflop | Time, memory |
|---|---|---|---|
| basic | `../octopi20_2026-12-14/octopi20_theta.args.json` | 1024/256/256 buckets, pie's "basic" rules | 193 s |
| first | `../realize_2026-12-14/realize20.args.json` | realization, 8 flops, 2 rounds (50M deals each) | 69 min, 4.4 GB |
| runA | `runA.args.json` | realization, 8 flops, 4 rounds of 30M deals, `average`, `smooth` 0.5, `max_spots` 8 | 82 min (machine shared with other agents' builds), 4.4 GB |
| runB | `runB.args.json` | as runA with 6 rounds: rounds 1-4 read runA's cached solves (resampled), rounds 5-6 solved | 47 min, 4.5 GB |
| runC | `runC.args.json` | as runA with 8 rounds: rounds 1-6 from the cache (resampled), 7-8 solved with the isomorphic build | 31 min, 3.7 GB |

All with 100M deals in the final sampling. (runA and runB used the earlier flop build, 16-bit non-isomorphic, two
flops at a time; the code now builds isomorphic games, 0.7 GB instead of 1.4 GB per flop, same values: `tree_iso3`.
A smoke run with the new build, `smoke.args.json`: 3.46 GB peak with two flops at a time, 3.98 GB with three, so it
stays at two.)

| Spot | basic | first | runA | runB | runC | Octopi |
|---|---|---|---|---|---|---|
| UTG open | 16.4 | 15.2 | 15.2 | 16.1 | 15.8 | 17.3 |
| UTG+1 open | 18.6 | 17.1 | 16.9 | 17.5 | 17.8 | 19.5 |
| LJ open | 21.3 | 19.3 | 19.7 | 20.0 | 19.9 | 22.3 |
| HJ open | 25.3 | 22.0 | 23.7 | 24.7 | 25.2 | 25.9 |
| CO open | 30.7 | 28.7 | 30.0 | 31.0 | 31.3 | 31.9 |
| BTN first in: jam / raise | 5.6 / 34.6 | 11.8 / 30.5 | 7.0 / 36.1 | 5.5 / 37.9 | 5.6 / 36.4 | 4.7 / 36.9 |
| SB first in: jam / raise / limp / fold | 12.7 / 19.2 / 52.8 / 15.3 | 24.3 / 12.4 / 39.9 / 23.4 | 21.7 / 2.0 / 57.3 / 19.0 | 21.3 / 0.7 / 57.4 / 20.6 | 23.0 / 0.5 / 58.6 / 17.9 | 11.0 / 20.3 / 53.0 / 15.7 |
| BB vs UTG open: call | 60.7 | 43.9 | 52.7 | 52.7 | 51.6 | 65.7 |
| BB vs UTG+1 open: call | 64.3 | 47.4 | 54.6 | 53.5 | 54.8 | 66.1 |
| BB vs LJ open: call | 64.5 | 46.3 | 58.1 | 57.0 | 57.3 | 67.5 |
| BB vs HJ open: call | 66.6 | 52.4 | 58.7 | 59.5 | 61.3 | 68.6 |
| BB vs CO open: call | 66.4 | 55.4 | 57.1 | 58.3 | 58.7 | 68.6 |
| BB vs BTN open: call | 64.3 | 47.3 | 54.0 | 54.4 | 53.0 | 66.5 |
| SB vs UTG open: call | 13.6 | 15.6 | 10.1 | 7.8 | 6.8 | 12.0 |
| SB vs CO open: call | 11.2 | 13.1 | 7.1 | 3.1 | 1.9 | 6.2 |
| SB vs BTN open: call | 8.3 | 10.9 | 2.0 | 2.0 | 0.0 | 3.9 |
| BB vs SB limp: raise / jam | 30.8 / 11.7 | 19.3 / 21.5 | 21.4 / 16.7 | 29.2 / 10.3 | 26.1 / 12.0 | 33.8 / 9.6 |
| Weighted mean gap to Octopi (points per action) | 1.43 | 3.62 | 3.03 | 2.72 | 2.66 | |

Gap = per spot the mean |frequency difference| over its actions, weighted by how often the spot is reached
(`summary.js`, the same weighting as the first attempt's README).

**Convergence (runB):**

| Round | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
|---|---|---|---|---|---|---|---|---|
| tables moved (rms per class, share of the pot) | - | 0.094 | 0.075 | 0.099 | 0.048 | 0.048 | 0.055 | 0.055 |
| flop-end frequencies moved (% of deals) | - | 34.3 | 14.9 | 5.8 | 4.9 | 3.5 | 3.8 | 3.4 |
| BB vs CO open: R BB (solved table, that round's flops) | 0.76 | 0.66 | 0.69 | 0.75 | 0.73 | 0.76 | 0.73 | 0.79 |
| 3-way share of flop-seeing deals | 39 % | 20 % | 12 % | 10 % | | 9 % | | |
| mean gap to Octopi after the final sampling | | | | 3.03 (runA) | | 2.72 (runB) | | 2.66 (runC) |

(Rounds 1-4 from runA, 5-6 from runB, 7-8 from runC; later runs read the earlier rounds' solves from the cache.)

The table change includes the flop draw (each round sees other flops, about 0.06-0.09 of the pot per class at 8 flops),
so it cannot go to zero; the ranges (frequencies) settle: 34 % -> 3.5 % of deals. Round 1 starts from the check-down
solution (everyone flats, the BB calls 90 %); its weight in the average is 1 of 21 by round 6.

**Reading:**
- Averaging and smoothing fixed what they were meant to fix: no more holes in the BB's range, the opens back near
  Octopi, the BB +3 to +7 points over the first attempt, the gap 3.62 -> 2.72 -> 2.66. Rounds 5-8 changed little (gap
  3.03 -> 2.72 -> 2.66, BB within 1-2 points, ranges moving 3-4 % of deals per round): this is the fixed point, and it
  is not Octopi's.
- What is left is structural (section 4): with exact heads-up postflop values the BB's flat realizes 0.73-0.76 (rounds 4-6) and
  calling is right for about 75 % of hands at theta's ranges, which theta's BB nearly does (73 % continue: 58 % call +
  16 % jam); Octopi continues with 85 %. The SB's first-in strategy is the biggest single difference (raise 1 % vs 20 %,
  jam 21 % vs 11 %): the SB-raise / BB-call pot (SPR 2.6) gives the SB 0.83-0.98 of its equity out of position.
- The bucket model's closeness to Octopi (1.43) likely means Octopi's postflop model is closer to a bucket abstraction
  than to exact heads-up play; GTO Wizard defends even more (69-75 %, its own tree and ante). Whether exact play or
  those solvers are right about the bottom of the BB's range is the referee's question, and the referee
  (`results/referee_bb_vs_co_20bb`) sided with exact play: those calls lose.


## Files

`*.args.json` (exact arguments), `*.log` (progress, timing, memory), `compare_*.txt/.json` (compare.js),
`realization_tables_*.json` (the `realization` part of each output), `summary.js` / `table.js` (tables above),
`post.sh` (compare + summary), `mkargs.py` (arguments), `octopi_ranges.py` (Octopi's ranges for a line),
`perflop_octopi_*.json` (per-flop solves of the referee spot), `smoothcheck_*.txt`, `tree_*.txt/.log`,
`3way_*_spot.json`, `smoke.args.json` / `smoke*.log` (memory check of the isomorphic build). The full outputs (`run*.json`, 30-40 MB) stay local (ignored).
