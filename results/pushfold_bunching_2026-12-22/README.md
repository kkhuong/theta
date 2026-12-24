# The bunching effect in push/fold (enumerated engine), 2026-12-22

Branch `theta-pushfold-bunching`. The players who folded before a showdown did not fold random hands; with
`bunching: "folded"` (now the default outside HRC mode) the enumerated push/fold engine conditions every two-way
showdown on the folders' fold ranges: who meets whom, and the board. Model: `crates/theta-preflop/src/bunching.rs`,
docs: `docs/reference/solver.md` ("The bunching effect"), `docs/USAGE.md` §5.

## 1. Equity check against an independent Monte Carlo

Spot: 8-max, 20bb, ChipEV, ante 0.125bb from every player (from the stack, so 20bb behind; total ante 1bb).
UTG..CO fold their GTO Wizard first-in fold ranges (UTG, UTG+1, LJ, HJ, CO), the BTN jams its GTO Wizard jam
range, the SB folds with its first-in fold frequencies (a stand-in for its fold range facing the jam); the BB's
hand against the jam. Ranges from the local GTO Wizard
reference packs (only aggregate numbers here). Monte Carlo: `examples/bunching_equity.rs`, rejection sampling of
every folder's hand from its fold range, 2,000,000 deals per hand, standard error 0.0003.

| BB hand | plain (no folders) | MC with folders | model, first order (v1 table) | model, second order (v2, ships) |
|---|---|---|---|---|
| TT  | 0.7197 | 0.6958 | 0.6977 | 0.6958 |
| AA  | 0.8615 | 0.8741 | 0.8719 | 0.8722 |
| 22  | 0.4535 | 0.4360 | 0.4422 | 0.4353 |
| 44  | 0.6067 | 0.5585 | 0.5636 | 0.5580 |
| A5s | 0.4844 | 0.4850 | 0.4836 | 0.4851 |
| KQo | 0.4607 | 0.4839 | 0.4832 | 0.4869 |
| 76s | 0.4402 | 0.4077 | 0.4140 | 0.4111 |
| A9o | 0.5721 | 0.5940 | 0.5910 | 0.5925 |

The plain table matches the MC without folders to 0.0003 (a check of the sampler). The second-order model is
within 0.002 of the Monte Carlo for every hand but two (KQo +0.003, 76s +0.003); the first-order model recovered
65-90 % of the shift for the small pairs and connectors, which is why the table was regenerated with the board's
rank moments (6.9 MB instead of 2 MB).

The two parts separately (Monte Carlo with the folders' cards put back for the board, so only whom the big blind
meets is conditioned; against the model without its board part):

| BB hand | MC range only | model range only |
|---|---|---|
| TT | 0.7104 | 0.7107 |
| AA | 0.8677 | 0.8672 |
| 22 | 0.4720 | 0.4710 |
| 44 | 0.5884 | 0.5893 |
| A5s | 0.4827 | 0.4828 |
| KQo | 0.4606 | 0.4603 |
| 76s | 0.4316 | 0.4317 |
| A9o | 0.5839 | 0.5828 |


## 2. Against GTO Wizard: call vs jam

Eleven last-to-act call-vs-jam spots from the local GTO Wizard reference (8-handed final tables, a 9-handed final
table bubble, a 24-left ladder spot, a 3-handed and a 6-handed final table, all ICM; and the 8-max 20bb chip EV
library). Every seat before the jammer is nodelocked to GTO Wizard's fold range at that node (and the jammer to
its per-class jam frequencies); theta then solves the big blind's call. "Edge" is the big blind's call-minus-fold
EV per hand class in big blinds; the gap is theta's edge against GTO Wizard's, weighted by the hand's reach.
Same build, same settings, only `bunching` differs (theta fast-test build of 2026-12-22, default iterations).

Ante structures: the 8- and 9-handed final tables and the ladder spot use a big-blind ante of 1bb (posted by the
big blind, blind first); the 3-handed and 6-handed final tables a regular ante of 0.167bb from every player; the
20bb library a regular ante of 0.125bb from every player. Antes come from the stack in every spot.

| spot | GTOW call % | theta call % none / folded | edge gap mean bb none / folded | edge gap max bb none / folded | mean edge bias bb none / folded |
|---|---|---|---|---|---|
| a1_ft_8 BB vs CO jam (ICM) | 22.7 | 23.38 / 23.98 | 0.280 / 0.022 | 0.606 / 0.097 | +0.253 / +0.003 |
| a1_ft_8 BB vs SB jam (ICM) | 18.69 | 17.5 / 19.31 | 0.596 / 0.077 | 1.303 / 0.280 | +0.423 / -0.029 |
| a1_ftbubble_9 BB vs SB jam (ICM) | 9.81 | 11.16 / 9.8 | 0.778 / 0.191 | 1.829 / 0.578 | +0.765 / -0.063 |
| a1_ladder_24 BB vs BTN jam (ICM) | 17.2 | 16.89 / 16.89 | 0.420 / 0.067 | 0.947 / 0.216 | +0.352 / -0.057 |
| a1_ladder_24 BB vs SB jam (ICM) | 39.88 | 41.78 / 40.27 | 0.260 / 0.025 | 0.576 / 0.155 | +0.217 / -0.012 |
| a2_ft_8 BB vs HJ jam (ICM) | 19.34 | 19.16 / 19.16 | 0.158 / 0.021 | 0.379 / 0.064 | +0.135 / +0.002 |
| a2_ft_8 BB vs SB jam (ICM) | 12.95 | 11.46 / 13.73 | 0.726 / 0.152 | 1.898 / 0.486 | +0.414 / -0.039 |
| b_3h BB vs SB jam (ICM) | 18.03 | 17.04 / 17.95 | 0.312 / 0.031 | 0.872 / 0.163 | +0.220 / +0.019 |
| b_ft_6 BB vs SB jam (ICM) | 16.15 | 15.99 / 16.44 | 0.635 / 0.070 | 1.414 / 0.433 | +0.539 / +0.013 |
| 20bb library BB vs BTN jam (chip EV) | 18.26 | 17.8 / 20.21 | 0.542 / 0.136 | 1.146 / 0.441 | +0.389 / +0.007 |
| 20bb library BB vs SB jam (chip EV) | 23.38 | 24.59 / 25.49 | 0.687 / 0.164 | 1.403 / 0.476 | +0.549 / +0.107 |
| **mean of 11 spots** | | call gap 0.90 / 0.73 pts | 0.490 / 0.087 | 1.125 / 0.308 | abs 0.387 / 0.032 |

edge gap mean smaller with the bunching effect in 11 of 11 spots

With the bunching effect the big blind's call edges are within 0.09bb of GTO Wizard's on average (0.49bb without),
the worst hand class within 0.31bb (1.13bb without), and the systematic bias (theta calling too wide: positive
edges where GTO Wizard has none) is gone: 0.39bb to 0.03bb. Every spot improves. The direction agrees with GTOpen
1.66.0's report of its blockers change (offsuit aces and kings call or shove more, small pairs and small suited
connectors less): in theta's tests small pairs gain less from calling and aces more.

Script: the local `acc_jam.sn` harness with the folds nodelocked (pfb variant); the spec files hold GTO Wizard data
and stay local.

## 3. Speed

Wall time of one `theta call nash` (enumerated push/fold, chip EV, everyone 20bb, ante 0.125bb from every player
from the stack, so 20bb behind after posting; 300 iterations; solve cache off), three runs each, the median.
Fast-test build (not release), 2026-12-22 21:47, on a heavily loaded Mac (load average about 50; other agents'
builds and solves running): **noisy**. Rerun with `scripts/bench.sh` in the night window with a release build
for clean numbers.

| players | `bunching: none` (s) | `bunching: folded` (s) | added |
|---|---|---|---|
| 6 | 1.75 (1.62-4.06) | 5.08 (4.86-5.41) | +3.3 s |
| 8 | 4.22 (3.28-4.28) | 8.57 (8.30-9.33) | +4.4 s |
| 9 | 11.90 (8.17-14.11) | 16.69 (14.08-17.02) | +4.8 s |

The cost is the folders' tables: one per set of folders (shared by its showdowns), rebuilt when a folder's range
moves by more than 0.002 in some hand class. Before that change (every table rebuilt before every iteration, one
per showdown) the first runs were 15.1 s (8 players) and 16.2 s (9 players) against 4.6 and 9.8 s without. The
added time is roughly a fixed few seconds per solve, so it matters most for small, fast solves; possible next
steps: build the tables at a coarser schedule early on (fictitious play's ranges move most in the first
iterations), or reuse tables between solves with the same fold ranges.

## 4. What is not covered

- Three-way showdowns (and ends with a third player all-in) keep the plain table: a dense rebuild per refresh is
  about 250M operations per end. Most of the effect is in the two-way call-vs-jam spots.
- No desktop/GUI toggle yet (the option is in the API, the CLI `--bunching` and saves' reports).
- HRC mode (`THETA_COMPAT=hrc`) keeps `bunching: none` by default, to match HRC.
