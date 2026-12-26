# Bet-size tree study (2026-12-22)

What a simplified flop bet-size tree costs against a rich reference tree, per player, measured exactly with Theta's own
solves. Program: `crates/theta-postflop/examples/tree_study.rs` (`tree_study list | estimate | run`). Raw results: `raw/*.jsonl`
(one line per tree; the reference tree first).

## Method

- **Reference tree F.** The preflop aggressor's first flop bet is offered at b20 b25 b33 b50 b70 b75 b80 b100 b150
  plus b200 (the owner asked for b20/b25, common in 3-bet pots and recent sims, and b70/b80, which other tools offer).
  b200 was left out of the first run because it stalled the solve; that was a solver bug, fixed on theta-zero-reach-fix
  (results/b200_stall_2026-12-23), and the 2026-12-23 rerun has b200 back in. The other player has no flop lead when OOP (it checks to the raiser
  and may check-raise to 60 % of the pot after calling), and a b33 stab after a check when IP. Flop raises: one size (60 %
  of the pot after calling) and all-in; a re-raise
  is all-in only. Turn and river: b75 and all-in for both players; raises are all-in only.
- **Simplified trees S** change only the aggressor's flop sizes (every other part of the tree is the same as F): one size
  (b20, b25, b33, b50, b75), two sizes (b20+b75, b25+b75, b33+b75, b33+b150, b25+b100), and "drop one" trees (F without one
  size, `drop_N`, including `drop_200`), which show what each single size is worth.
- **Measuring the loss (nodelock and best response).** F and each S are solved to the same accuracy. For each player, S's
  strategy for that player is nodelocked into F at every one of that player's decisions on every runout, and the other player's best
  response in F is computed exactly (one walk, no solving). Where the other player uses a size S does not have, the
  nodelocked player answers as S answers the nearest size S has (action translation: nearest by size as a share of the
  pot after calling; all-in to all-in), which is how a player who studied the simplified tree would play. The player's EV
  loss is the other player's best-response value against S's strategy minus the same against F's own strategy, in bb and %
  of the pot (chip EV, no rake, 1bb = 10 chips).
- **Noise.** Both sides are exact best responses, so the only error is how far F's own strategy is from F's equilibrium:
  the true loss lies between the number shown and that number plus F's gap for that player (`noise_band_bb` in the raw
  lines; at most F's exploitability).
- **Check of the method.** Nodelocking F's own solved strategy into F (`--trees self`) must lose exactly 0 for both
  players (every decision maps to itself): see "Validation" below.
- **Ante:** none (no BB ante, no per-player ante). Pots are the 3-bet and its call plus the dead blinds: chip EV, no ICM.
- **Stacks:** 100bb starting stacks; behind on the flop: 92bb (CO vs BTN 3-bet, SPR 5.3) and 89bb (BB vs BTN 3-bet, SPR 4.0).
- Time and memory saved: S's solve time and tree memory against F's at the same accuracy (the Mac was heavily loaded by
  other jobs, so the times are rough; the memory is exact).

## Spots

Rerun 2026-12-23 (branch theta-tree-study-rerun: batch-1222e plus theta-zero-reach-fix, b200 back in the reference
tree), in this order, one spot per process, `--accuracy 0.3 --max-iters 1500`, 4 threads at nice 5 beside other jobs:

| spot | preflop | board | pot | behind | SPR | flop aggressor |
|---|---|---|---|---|---|---|
| 3bp100_co_btn_t84r | BTN 3-bets to 8bb, CO calls | Ts8c4d | 17.5bb | 92bb | 5.3 | BTN (IP) |
| 3bp100_bb_btn_a94r | BTN opens, BB 3-bets to 11bb, BTN calls | Ac9d4h | 22.5bb | 89bb | 4.0 | BB (OOP) |
| 3bp100_bb_btn_k72r | BTN opens, BB 3-bets to 11bb, BTN calls | Kh7d2c | 22.5bb | 89bb | 4.0 | BB (OOP) |

    T=self,b20,b25,b33,b50,b75,b20_b75,b25_b75,b33_b75,b33_b150,b25_b100,drop_20,drop_25,drop_33,drop_50,drop_70,drop_75,drop_80,drop_100,drop_150,drop_200
    RAYON_NUM_THREADS=4 nice -n 5 target/release/examples/tree_study run SPOT results/tree_study_2026-12-22/raw --trees $T --accuracy 0.3 --max-iters 1500

## Results

How to read: "loss" is what that player gives up in the reference game by playing the simplified tree's strategy (the
other player best-responds with the full menu). The aggressor's loss is the real price of a simpler betting menu. The
defender's loss is the price of having only studied defending against the simplified menu's sizes: facing a size it
never saw, it defends as it would against the nearest size it knows, and an opponent who knows exactly how it will
answer picks the size that hurts most. It is a worst case against a perfect exploiter, not what a population costs you.
Loss in bb and % of the starting pot; the true loss lies between the number and the number plus the noise band (so
small negative numbers are 0). "Fallbacks": decisions with no counterpart in the simplified tree, left at the reference
strategy (see Validation).

<!-- results:begin -->
### 3bp100_co_btn_t84r: 3-bet pot BTN (8bb) vs CO call, 100bb (CO OOP), board Ts8c4d

Pot 17.5bb, 92.0bb behind (SPR 5.3), no ante, chip EV. Flop aggressor: IP. Reference tree: 180 iterations, 0.298 % of the pot (gaps OOP 0.051bb, IP 0.053bb), 1.17 GB, 54 s on 4 threads (noisy).
Reference strategy, aggressor's first flop action (IP after the check): check 8 %, b20 26 %, b25 26 %, b33 24 %, b50 14 %, b70 1 %, b75 1 %, b80 1 %.

| tree | OOP loss bb | OOP % pot | IP loss bb | IP % pot | noise band OOP / IP (bb) | fallbacks OOP / IP | iterations | memory saved | time saved (noisy) |
|---|---|---|---|---|---|---|---|---|---|
| self | 0.000 | 0.00 | 0.000 | 0.00 | +0.053 / +0.051 | 0 / 0 | 180 | 0 % | 100 % |
| b20 | 15.459 | 88.34 | 0.014 | 0.08 | +0.053 / +0.051 | 0 / 0 | 140 | 76 % | 82 % |
| b25 | 13.843 | 79.10 | -0.006 | -0.03 | +0.053 / +0.051 | 0 / 0 | 140 | 76 % | 82 % |
| b33 | 10.970 | 62.69 | 0.001 | 0.01 | +0.053 / +0.051 | 0 / 0 | 140 | 76 % | 82 % |
| b50 | 5.893 | 33.67 | 0.072 | 0.41 | +0.053 / +0.051 | 4.2 % / 4.2 % | 140 | 80 % | 84 % |
| b75 | 3.056 | 17.46 | 0.232 | 1.33 | +0.053 / +0.051 | 18.2 % / 18.2 % | 140 | 84 % | 87 % |
| b20_b75 | 3.358 | 19.19 | 0.010 | 0.06 | +0.053 / +0.051 | 3.5 % / 3.5 % | 200 | 70 % | 66 % |
| b25_b75 | 3.356 | 19.18 | -0.011 | -0.06 | +0.053 / +0.051 | 3.5 % / 3.5 % | 180 | 70 % | 69 % |
| b33_b75 | 2.930 | 16.74 | 0.004 | 0.02 | +0.053 / +0.051 | 3.5 % / 3.5 % | 160 | 70 % | 73 % |
| b33_b150 | 2.870 | 16.40 | -0.005 | -0.03 | +0.053 / +0.051 | 0 / 0 | 160 | 70 % | 75 % |
| b25_b100 | 2.004 | 11.45 | -0.008 | -0.04 | +0.053 / +0.051 | 3.5 % / 3.5 % | 180 | 70 % | 70 % |
| drop_20 | 0.204 | 1.17 | -0.001 | -0.01 | +0.053 / +0.051 | 0 / 0 | 200 | 15 % | 7 % |
| drop_25 | 0.290 | 1.66 | -0.002 | -0.01 | +0.053 / +0.051 | 0 / 0 | 200 | 15 % | 6 % |
| drop_33 | 0.477 | 2.73 | -0.001 | -0.01 | +0.053 / +0.051 | 0 / 0 | 200 | 15 % | 5 % |
| drop_50 | 0.576 | 3.29 | -0.019 | -0.11 | +0.053 / +0.051 | 3.5 % / 3.5 % | 200 | 11 % | -1 % |
| drop_70 | 0.086 | 0.49 | -0.003 | -0.02 | +0.053 / +0.051 | 0 / 0 | 180 | 7 % | 10 % |
| drop_75 | 0.076 | 0.44 | -0.003 | -0.02 | +0.053 / +0.051 | 0 / 0 | 180 | 7 % | 8 % |
| drop_80 | 0.015 | 0.09 | -0.003 | -0.02 | +0.053 / +0.051 | 0 / 0 | 180 | 7 % | 8 % |
| drop_100 | 0.267 | 1.53 | -0.006 | -0.03 | +0.053 / +0.051 | 0 / 0 | 180 | 7 % | -87 % |
| drop_150 | 0.044 | 0.25 | -0.004 | -0.02 | +0.053 / +0.051 | 3.5 % / 3.5 % | 180 | 7 % | -86 % |
| drop_200 | -0.003 | -0.02 | -0.009 | -0.05 | +0.053 / +0.051 | 0 / 0 | 200 | 2 % | -120 % |

### 3bp100_bb_btn_a94r: 3-bet pot BB (11bb) vs BTN call, 100bb, board Ac9d4h

Pot 22.5bb, 89.0bb behind (SPR 4.0), no ante, chip EV. Flop aggressor: OOP. Reference tree: 180 iterations, 0.290 % of the pot (gaps OOP 0.081bb, IP 0.050bb), 1.15 GB, 119 s on 4 threads (noisy).
Reference strategy, aggressor's first flop action (OOP first to act): check 3 %, b20 25 %, b25 23 %, b33 24 %, b50 15 %, b70 5 %, b75 3 %, b80 1 %.

| tree | OOP loss bb | OOP % pot | IP loss bb | IP % pot | noise band OOP / IP (bb) | fallbacks OOP / IP | iterations | memory saved | time saved (noisy) |
|---|---|---|---|---|---|---|---|---|---|
| self | 0.000 | 0.00 | 0.000 | 0.00 | +0.050 / +0.081 | 0 / 0 | 180 | 0 % | 100 % |
| b20 | 0.182 | 0.81 | 20.042 | 89.08 | +0.050 / +0.081 | 0 / 0 | 140 | 64 % | 74 % |
| b25 | 0.098 | 0.44 | 17.711 | 78.72 | +0.050 / +0.081 | 1.6 % / 1.6 % | 140 | 69 % | 76 % |
| b33 | 0.026 | 0.12 | 14.507 | 64.47 | +0.050 / +0.081 | 9.6 % / 9.6 % | 140 | 74 % | 64 % |
| b50 | 0.101 | 0.45 | 8.296 | 36.87 | +0.050 / +0.081 | 9.6 % / 9.6 % | 140 | 74 % | 73 % |
| b75 | 0.212 | 0.94 | 5.346 | 23.76 | +0.050 / +0.081 | 9.6 % / 9.6 % | 160 | 74 % | 72 % |
| b20_b75 | 0.016 | 0.07 | 4.360 | 19.38 | +0.050 / +0.081 | 0 / 0 | 180 | 57 % | 53 % |
| b25_b75 | 0.013 | 0.06 | 4.424 | 19.66 | +0.050 / +0.081 | 1.6 % / 1.6 % | 160 | 61 % | 64 % |
| b33_b75 | 0.027 | 0.12 | 4.597 | 20.43 | +0.050 / +0.081 | 9.6 % / 9.6 % | 160 | 66 % | 65 % |
| b33_b150 | 0.045 | 0.20 | 5.455 | 24.24 | +0.050 / +0.081 | 21.6 % / 21.6 % | 200 | 71 % | 54 % |
| b25_b100 | 0.067 | 0.30 | 3.525 | 15.67 | +0.050 / +0.081 | 1.6 % / 1.6 % | 160 | 61 % | 59 % |
| drop_20 | -0.001 | -0.00 | 0.331 | 1.47 | +0.050 / +0.081 | 1.6 % / 1.6 % | 180 | 17 % | -58 % |
| drop_25 | -0.000 | -0.00 | 0.461 | 2.05 | +0.050 / +0.081 | 0 / 0 | 180 | 13 % | -73 % |
| drop_33 | -0.002 | -0.01 | 0.703 | 3.12 | +0.050 / +0.081 | 0 / 0 | 180 | 8 % | -60 % |
| drop_50 | 0.003 | 0.01 | 1.084 | 4.82 | +0.050 / +0.081 | 0 / 0 | 160 | 8 % | -105 % |
| drop_70 | 0.001 | 0.01 | 0.156 | 0.69 | +0.050 / +0.081 | 0 / 0 | 180 | 8 % | -80 % |
| drop_75 | -0.005 | -0.02 | 0.149 | 0.66 | +0.050 / +0.081 | 0 / 0 | 160 | 8 % | -27 % |
| drop_80 | -0.008 | -0.04 | 0.067 | 0.30 | +0.050 / +0.081 | 0 / 0 | 160 | 8 % | -19 % |
| drop_100 | -0.000 | -0.00 | 0.515 | 2.29 | +0.050 / +0.081 | 0 / 0 | 160 | 8 % | -40 % |
| drop_150 | 0.002 | 0.01 | 0.420 | 1.86 | +0.050 / +0.081 | 1.6 % / 1.6 % | 160 | 3 % | 15 % |
| drop_200 | 0.003 | 0.01 | 0.094 | 0.42 | +0.050 / +0.081 | 0 / 0 | 180 | 1 % | -20 % |

### 3bp100_bb_btn_k72r: 3-bet pot BB (11bb) vs BTN call, 100bb, board Kh7d2c

Pot 22.5bb, 89.0bb behind (SPR 4.0), no ante, chip EV. Flop aggressor: OOP. Reference tree: 240 iterations, 0.294 % of the pot (gaps OOP 0.096bb, IP 0.037bb), 1.21 GB, 429 s on 4 threads (noisy).
Reference strategy, aggressor's first flop action (OOP first to act): check 7 %, b20 10 %, b25 13 %, b33 19 %, b50 25 %, b70 13 %, b75 9 %, b80 3 %.

| tree | OOP loss bb | OOP % pot | IP loss bb | IP % pot | noise band OOP / IP (bb) | fallbacks OOP / IP | iterations | memory saved | time saved (noisy) |
|---|---|---|---|---|---|---|---|---|---|
| self | 0.000 | 0.00 | 0.000 | 0.00 | +0.037 / +0.096 | 0 / 0 | 240 | 0 % | 100 % |
| b20 | 0.291 | 1.29 | 22.721 | 100.98 | +0.037 / +0.096 | 0 / 0 | 180 | 64 % | 78 % |
| b25 | 0.158 | 0.70 | 20.207 | 89.81 | +0.037 / +0.096 | 1.6 % / 1.6 % | 160 | 69 % | 87 % |
| b33 | 0.029 | 0.13 | 16.934 | 75.26 | +0.037 / +0.096 | 9.6 % / 9.6 % | 160 | 74 % | 89 % |
| b50 | -0.038 | -0.17 | 11.255 | 50.02 | +0.037 / +0.096 | 9.6 % / 9.6 % | 160 | 74 % | 89 % |
| b75 | 0.113 | 0.50 | 6.830 | 30.36 | +0.037 / +0.096 | 9.6 % / 9.6 % | 140 | 74 % | 90 % |
| b20_b75 | 0.081 | 0.36 | 6.589 | 29.28 | +0.037 / +0.096 | 0 / 0 | 180 | 57 % | 79 % |
| b25_b75 | 0.051 | 0.23 | 6.616 | 29.41 | +0.037 / +0.096 | 1.6 % / 1.6 % | 160 | 61 % | 84 % |
| b33_b75 | 0.029 | 0.13 | 6.697 | 29.76 | +0.037 / +0.096 | 9.6 % / 9.6 % | 160 | 66 % | 84 % |
| b33_b150 | 0.033 | 0.15 | 5.932 | 26.36 | +0.037 / +0.096 | 21.6 % / 21.6 % | 160 | 71 % | 89 % |
| b25_b100 | 0.125 | 0.56 | 4.522 | 20.10 | +0.037 / +0.096 | 1.6 % / 1.6 % | 180 | 61 % | 88 % |
| drop_20 | -0.009 | -0.04 | 0.350 | 1.55 | +0.037 / +0.096 | 1.6 % / 1.6 % | 280 | 17 % | 54 % |
| drop_25 | 0.000 | 0.00 | 0.548 | 2.44 | +0.037 / +0.096 | 0 / 0 | 200 | 13 % | 64 % |
| drop_33 | -0.001 | -0.00 | 0.928 | 4.12 | +0.037 / +0.096 | 0 / 0 | 280 | 8 % | 43 % |
| drop_50 | 0.031 | 0.14 | 1.238 | 5.50 | +0.037 / +0.096 | 0 / 0 | 200 | 8 % | 51 % |
| drop_70 | 0.000 | 0.00 | 0.198 | 0.88 | +0.037 / +0.096 | 0 / 0 | 280 | 8 % | 42 % |
| drop_75 | -0.002 | -0.01 | 0.183 | 0.81 | +0.037 / +0.096 | 0 / 0 | 200 | 8 % | 58 % |
| drop_80 | 0.000 | 0.00 | 0.121 | 0.54 | +0.037 / +0.096 | 0 / 0 | 200 | 8 % | 67 % |
| drop_100 | -0.007 | -0.03 | 0.931 | 4.14 | +0.037 / +0.096 | 0 / 0 | 240 | 8 % | 81 % |
| drop_150 | -0.003 | -0.01 | 0.273 | 1.22 | +0.037 / +0.096 | 1.6 % / 1.6 % | 220 | 3 % | 8 % |
| drop_200 | -0.003 | -0.01 | 0.031 | 0.14 | +0.037 / +0.096 | 0 / 0 | 240 | 1 % | 10 % |

<!-- results:end -->

## Summary in poker terms

All spots: 100bb 3-bet pots, no ante (no BB ante, no per-player ante), chip EV, no rake.

<!-- summary:begin -->
**3bp100_co_btn_t84r (BTN 3-bets, CO calls; BTN in position, SPR 5.3, Ts8c4d).** On this low, connected-but-dry
board the 3-bettor in position barely needs a menu. The full solve bets small almost every time it is checked to (b20,
b25 and b33 about a quarter each, b50 14 %, check 8 %; b70+ about 3 %, b200 never). Any one small size (b20, b25 or
b33) loses BTN nothing measurable (within the 0.05bb noise); b50 alone costs 0.07bb (0.4 % of the pot) and b75 alone
0.23bb (1.3 %). Dropping any single size from the full menu costs BTN nothing. So BTN can play T84r 3-bet pots with
one small c-bet (b25 or b33) and lose nothing.
For the caller (CO) the story is about what it has studied facing: a CO who only studied defending against one small
size and plays every other size as if it were that one can be exploited hard by a BTN who knows it (10.9 to 15.5bb, the
BTN overbets into a defence built for b20-b33). Two-size practice cuts that to 2-3.4bb (b25+b100 best at 2.0bb), and
drop-one trees show which sizes the defender must have seen: b50 (0.58bb) and b33 (0.48bb) most, then b25 (0.29bb),
b100 (0.27bb) and b20 (0.20bb); b70, b75, b80, b150 and b200 each matter little (0.0-0.09bb) because neighbouring sizes
cover them.

**3bp100_bb_btn_a94r (BB 3-bets, BTN calls; BB out of position, SPR 4.0, Ac9d4h).** The 3-bettor leads almost its
whole range on this ace-high board (check 3 %; b20, b25 and b33 about a quarter each, b50 15 %, b70-b80 9 %, b100+
under 1 %). One size costs BB a little more here than BTN on T84r: b33 alone is the best single size (0.03bb, inside the
0.05bb noise), b25 alone 0.10bb, b50 0.10bb, b20 0.18bb, b75 0.21bb (0.9 % of the pot). Small plus big fixes it:
b25+b75 and b20+b75 lose 0.01-0.02bb, b33+b75 0.03bb. Dropping any single size from the full menu costs BB nothing.
So the OOP 3-bettor can use b33 alone, or b25+b75 to be exact.
The caller (BTN) again needs to have seen the sizes: a defence studied against one size is exploitable for 5.3-20bb,
two sizes 3.5-5.5bb (b25+b100 best at 3.5bb). Drop-one: b50 (1.08bb), b33 (0.70bb), b100 (0.52bb), b25 (0.46bb), b150
(0.42bb) and b20 (0.33bb) matter; b70, b75, b80 and b200 cover each other (0.07-0.16bb).

**3bp100_bb_btn_k72r (BB 3-bets, BTN calls; BB out of position, SPR 4.0, Kh7d2c).** On the dry king-high board the
3-bettor still leads 93 % but bigger: b50 25 %, b33 19 %, b70-b80 25 %, b20-b25 23 %. Here b50 alone is the best single
size (0.00bb, noise 0.04bb), b33 alone 0.03bb, b33+b75 and b33+b150 0.03bb; small-only menus cost more: b25 alone
0.16bb, b20 alone 0.29bb (1.3 % of the pot), and b75 alone 0.11bb. Dropping any single size costs BB nothing.
The caller (BTN): one-size study 6.8-22.7bb exploitable, two sizes 4.5-6.7bb (b25+b100 best); drop-one: b50 (1.24bb),
b33 and b100 (0.93bb each), b25 (0.55bb), b20 (0.35bb), b150 (0.27bb), b70/b75/b80 (0.12-0.20bb), b200 (0.03bb).

**Across the three spots.**
- *The bettor's menu:* in these 100bb 3-bet pots (SPR 4-5) the preflop aggressor gives up nothing measurable (within
  0.05bb, 0.3 % of the pot) with **one well-chosen flop size**, in position or out of it: b25 or b33 on low connected
  T84r (BTN IP), b33 on A94r (BB OOP), b50 or b33 on dry K72r (BB OOP). **b33 is the safe single size on all three**
  (0.00-0.03bb). The wrong single size costs 0.2-0.3bb (about 1 % of the pot): b75 on T84r, b20 or b75 on A94r, b20 on K72r. Two
  sizes (small + b75) never beat b33 alone by more than the noise. No single size in the rich menu is worth anything to
  the bettor once the others are there (every drop-one tree 0.00bb).
- *b200 (flop overbet):* the full solve never uses it on these boards, and dropping it costs the bettor 0 and the caller
  0.00-0.09bb. Overbets don't belong on the flop in 3-bet pots at SPR 4-5.
- *The caller's homework:* the big numbers are for the player who faces the bets. A caller who has only studied one size
  and answers every size as the nearest one it knows can be exploited for 3-23bb (17-100 % of the pot) by a bettor who
  knows exactly how it plays; with two sizes studied, 2-7bb. This is a worst case against a perfect exploiter, but it
  says which sizes to study facing: **b33, b50 and b100** matter most (0.3-1.2bb each when missing), b20/b25 next
  (0.2-0.55bb), while b70, b75 and b80 stand in for each other and b150/b200 are mostly covered by b100 (0.0-0.42bb). On these boards the IP
  caller in BB-vs-BTN pots (SPR 4.0) loses more from missing sizes than the OOP caller in CO-vs-BTN (SPR 5.3).
- Scope: three boards, 3-bet pots only (the SRP spots need a bigger machine, below); turn and river fixed at b75 +
  all-in; nearest-size translation (a smarter translation would shrink the caller's numbers).
<!-- summary:end -->

## Validation

Rerun 2026-12-23 (translator fix in, b200 solver fix merged from theta-zero-reach-fix, b200 back in the reference tree):

- **Self check passed on all three spots** (t84r, a94r, k72r): `self` loses 0.000bb for both players with every decision translated
  (337,435 OOP and 337,425 IP decisions on 3bp100_co_btn_t84r, 0 fallbacks). The numbers below are trusted.
- **b200 no longer stalls**: the full reference tree with b200 reached 0.298 % of the pot in 180 iterations on
  3bp100_co_btn_t84r (it stuck at 4.9 % before the fix).
- **Fallbacks** (decisions left at the reference strategy because the simplified tree has no counterpart): only in
  flop-raised pots, where the simplified tree's bigger flop size leaves less behind, so the reference tree's turn or
  river b75 maps to the simplified tree's all-in; the reference player facing an all-in raise over its b75 then has no
  counterpart decision (in the simplified tree it was the one all-in). Up to 18 % of decisions in the b75 tree on
  3bp100_co_btn_t84r, 3.5 % in most trees, 0 in many; all deep in raised pots with little reach. Keeping the reference
  strategy there likely understates the loss slightly; not fixed in this rerun.
- **Translator crash fixed (2026-12-23)**: on 3bp100_bb_btn_a94r the drop_150 tree panicked (a card token parsed as a
  bet size) where the simplified tree's translated line had already closed the street but the reference line still
  had a bet to answer. That case is now a fallback like the others (`is a deal in S`). drop_150 and drop_200 were rerun
  in a second process with the fixed program; its reference solve was bit-identical (same best-response and EV chips,
  `raw/3bp100_bb_btn_a94r.tail_reference.jsonl`), and their two lines were appended to the spot's file.
  On 3bp100_bb_btn_k72r the same two trees were run early in a second process with the fixed program (the first process,
  started before the fix, was stopped after drop_100); its reference was bit-identical too
  (`raw/3bp100_bb_btn_k72r.tail_reference.jsonl`).
- Timings are noisy (other jobs on the Mac; one spot's "time saved" swung from +10 % to -120 % with load).

Status on 2026-12-22 (the Mac was shared with several build and data jobs; the gate held most solves for hours on
memory and disk):

- **Found: b200 stalls the solve.** With b200 offered beside the smaller sizes, the reference tree on 3bp100_co_btn_t84r
  stopped converging: IP's best-response gain stayed at about 17 chips (1.7 bb, about 10 % of the pot) from iteration 50 to
  1500 while OOP's fell to 0, total exploitability 4.85 % of the pot after 1500 iterations; IP after a check used b35, b44
  and b58 about a third of the time each and never checked back. Probes (`tree_study probe SPOT TREE ITERS`, exploitability
  and both players' gaps every 50 iterations):

  | aggressor's flop sizes | 50 it | 100 it | 150 it | 300 it |
  |---|---|---|---|---|
  | b20 … b150 + b200 (old F) | 6.54 % | 5.40 % | 5.10 % | 4.92 % (IP gap stuck at 17 chips) |
  | b25 … b150 + b200 (drop_20) | 6.76 % | 5.78 % | 5.40 % | |
  | b20 … b150 (drop_200) | 2.88 % | 0.91 % | | |
  | b33 + b150 | 2.91 % | 0.85 % | 0.34 % | |
  | b200 alone | 1.79 % | 0.46 % | 0.21 % | 0.12 % at 200 |

  So b200 alone is fine and every size but b200 is fine; the combination stalls. The reference tree now leaves b200 out,
  and the stall is reported as a solver issue to investigate (the quality suite should get a spot for it once explained).
  Not yet known whether the cause is the tree or the solver.
- **Self check** (`--trees self`: F's own solved strategy nodelocked into F) caught a bug in the program's action
  translation. On 3bp100_co_btn_t84r it "lost" 0.34 bb (OOP) and 0.52 bb (IP) instead of 0, with turn and river decisions
  falling back to the reference strategy. Cause: the `b<to>` tokens in a path count the chips put in since the flop
  (all streets), but the translator reset each player's chips at every new card, so turn and river bets were measured
  against the wrong pot. Fixed 2026-12-22 (`St` keeps the totals since the flop). `tree_study translate SPOT TREE PATH`
  prints each step of the mapping; on the line above every action now maps to itself (b58 → b58, b233 → b233, river
  b714 → b714). The first 3-bet-pot results, from before the fix, were thrown away. The rerun, self check first, is
  queued for after tonight's merge train.
- With b200 out, the reference tree converges normally: 3bp100_co_btn_t84r reached 0.246 % of the pot in 200 iterations
  (309 s on 4 threads with the machine loaded, 1.14 GB).

## Not run on the Mac: the SRP spots (pod job)

The 100bb and 40bb single-raised pots need reference trees of 5-9 GB (f32; about half with `--low-memory`, f32 regrets
without strategy sums, the last iterate as the answer), more than the shared 18 GB Mac could hold beside the other jobs
on 2026-12-22. Estimates (`tree_study estimate SPOT full`, isomorphic tree):

| spot | hands OOP/IP | reference tree f32 | one-size tree f32 |
|---|---|---|---|
| srp100_btn_bb_k72r | 432 / 333 | 8.95 GB | 1.40 GB |
| srp100_co_btn_q64r | 251 / 207 | 5.05 GB | 0.86 GB |
| srp40_btn_bb_k72r | 491 / 429 | 7.82 GB | 1.45 GB |
| 3bp100_bb_btn_a94r | 107 / 108 | 1.33 GB | 0.37 GB |
| 3bp100_co_btn_t84r | 95 / 92 | 1.37 GB | 0.35 GB |

(Measured with b200 in the reference tree; without it about 10 % less.) Pod job: one CPU pod with 32 GB+ RAM and 16+
cores, from the repository at this branch:

    cargo build --release -p theta-postflop --example tree_study
    T=b20,b25,b33,b50,b75,b20_b75,b25_b75,b33_b75,b33_b150,b25_b100,drop_20,drop_25,drop_33,drop_50,drop_70,drop_75,drop_80,drop_100,drop_150
    for s in srp100_btn_bb_k72r srp100_btn_bb_a83r srp100_btn_bb_t98tt srp100_btn_bb_554r srp100_co_btn_q64r \
             srp100_co_btn_j95tt srp40_btn_bb_k72r srp40_btn_bb_865tt; do
      RAYON_NUM_THREADS=16 target/release/examples/tree_study run $s results/tree_study_2026-12-22/raw --trees self,$T --accuracy 0.3
    done

Expected: about 9 GB peak per SRP spot (reference tree plus one simplified tree); the reference solve about 1.3 s per
iteration on 4 Apple cores by the estimate, a few hundred iterations to 0.3 % of the pot, so roughly 5-10 minutes per
reference solve on 16 cores and 1-2 hours per spot with the drop-one trees (each nearly the reference's size). Run one
spot per pod process; two at once on a 64 GB pod.
