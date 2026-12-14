# theta with exact postflop values, second attempt: smoothing, averaged rounds, tree and multiway checks (2026-12-14)

Stream W9 ("realize2"), after `results/realize_2026-12-14` (first attempt: BB defends 44-55 % vs Octopi's 66-69 %,
mean gap 3.62 vs the bucket model's 1.43).

__SUMMARY__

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

__BENCH__

## Files

`*.args.json` (exact arguments), `*.log` (progress, timing, memory), `compare_*.txt/.json` (compare.js),
`realization_tables_*.json` (the `realization` part of each output), `summary.js` / `table.js` (tables above),
`post.sh` (compare + summary), `mkargs.py` (arguments), `octopi_ranges.py` (Octopi's ranges for a line),
`perflop_octopi_*.json` (per-flop solves of the referee spot), `smoothcheck_*.txt`, `tree_*.txt/.log`,
`3way_*_spot.json`. The full outputs (`run*.json`, 30-40 MB) stay local (ignored).
