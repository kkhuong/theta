# Averaging weights t^3 and t^4 in the fast loop (2026-12-24)

Follows `../averaging_weight_2026-12-23` (108 heads-up runs, the exponent outside the fast loop). The average strategy weights
iteration t by t^2; this measures t^3 and t^4 in the solver's own loop, on the cases that study left out.

**Status: t^4 is the default for 2-way solves that start on the turn (2026-12-24); flops, rivers and 3-way solves keep t^2.** Every exponent can still be chosen.
**Later the same day:** flops with one pot or more behind average with t^4 too, after a fresh test (`../averaging_flop_check_2026-12-24`). What this page says about flops keeping t^2 now holds below one pot.
Independently reviewed: `REVIEW.md` (its fixes, its own turns, the NVIDIA run). Metal has not been run (`MAC_CHECKS.md`, repository root). The sections below were measured with t^2 as the default.

## Answer

A pass rule was fixed before the wide sweep was looked at: a street moves to t^4 unless the group's total time is not lower, or more than about 5 % of
realistic spots are over 10 % slower at 0.3 % or 0.1 % of the pot.

| Street | Spots | Time saved by t^4, 0.3 % / 0.1 % | Over 10 % slower, 0.3 % / 0.1 % | Verdict | t^3: time saved | over 10 % slower |
|---|---|---|---|---|---|---|
| Turn | 551 | 8.9 / 8.8 % | 1.6 / 1.5 % | **passes** | 7.4 / 7.8 % | 0.7 / 0.4 % |
| Flop | 213 | 8.1 / 8.9 % | **6.1** / 3.3 % | **narrowly misses** (at 0.3 %) | 6.9 / 8.0 % | 2.3 / 1.9 % |

- **What the flop misses are.** All 13 at 0.3 % have half a pot behind and need 20 to 40 iterations with t^2; 12 lose one check step (5 iterations), one loses two. With
  one pot or more behind, 0 of 81 flops are over 10 % slower at 0.3 % and 1 of 81 at 0.1 %. This split was made after seeing the result, so it explains the miss; it does not turn it into a pass.
- **Decided: t^4 for turns, t^2 for rivers.** Flops keep t^2, since the rule failed. What could change that: t^4 (more time saved, small losses on very shallow flops), t^3 (passes the rule as it stands) and t^4 only with at least one
  pot behind (needs a fresh set of flops to confirm).
- **Rivers keep t^2.** t^4 is faster at the median there too, but polar rivers have a real tail (102 of 2,000 worse at 0.1 %, up to 1.8 times), and a river solves in milliseconds.
- **The first study's "never needs more iterations" does not hold in general**; it held on its 108 spots.
- **At equal exploitability the answer is as good**, usually a little closer to the reference, with exceptions on polar and narrow rivers.
- **What a solve does with it.** The counts here come from checks 5 iterations apart; a solve checks every 10 iterations at most, later every 50. On that grid the turns save 7.8 / 8.5 % of
  the time at 0.3 / 0.1 %, 1.1 / 1.6 % of them are over 10 % slower, and 59 / 51 % stop at the same check as with t^2.
- **At the same iteration t^4 is usually ahead, but it jumps more often** (raw traces of `late_jumps_2026-12-24`, 128 turns; `same_iteration.py`): lower exploitability on 128 of 128 turns after 100 iterations, 126 after 200, 122 of 127 after 300, 75 of 86 after 600. Late in a solve the average can
  get worse again: on 13 of 96 turns with t^4 against 6 with t^2, the largest a rise from 0.10 to 0.96 % of the pot. To a target, with every jump counted, t^4 needs 0.88 / 0.93 times the iterations at 0.3 / 0.1 %.
- **Iterations saved are time saved**: an iteration costs the same under every weight.

## Where it is worse

Iterations t^2 / t^3 / t^4, checks 5 apart:

| Case | |
|---|---|
| Polar river (KK,65s against QQ, one pot-size bet, 1 pot behind) | 0.5 %: 60 / 70 / 105; 0.3 %: 105 / 110 / 165; 0.1 %: 280 / 340 / 365; 0.01 %: 3,240 / 4,025 / 5,130 |
| Polar river, 5 pots behind, several sizes | 0.02 %: 450 / 600 / 600; 0.01 %: 750 / 1,060 / 1,300 (equal at 0.1 %) |
| Narrow river (4 classes each) | 0.5 %: 70 / 70 / 85; 0.05 %: 170 / 170 / 205 |
| Turn, nuts or air against overpairs | 0.1 %: 175 / 185 / 195; 0.01 %: 375 / 355 / 410 |
| Very tight targets on rivers (0.01 %) | t^4 worse on 48 of 189 random rivers and 575 of 2,000 polar ones |
| River under ICM | 0.02 %: 350 / 355 / 360; 0.01 %: 540 / 520 / 570 |
| River, range-check nodelock | 0.01 %: 345 / 345 / 395 |
| Head starts after an edit | 0.05 %: t^4 worse than t^2 on 18 of 50 (medians equal); worse on 1 to 4 of 50 at looser targets |
| Turn 12 pots deep | 0.05 %: 910 / 910 / 930 |

Every other row is in "Named cases" below. Small differences at loose targets (5 iterations out of 20 or 30) are one check apart.

**Why polar rivers** (a reading, not proven): with a few hands per side the strategies circle the answer instead of settling. t^4 keeps fewer
of the latest turns of that circle in the average (the effective window is about T/5 against T/3), so it cancels less. The regrets are the same bits
under every weight (`averaging_exponent_leaves_the_regrets_alone`): only the average differs.

## The wide sweep

Ten textures (four boards each; a random turn card), eight pairs of ranges (wide, narrow, capped, 3-bet and 4-bet pots, polar against condensed and the reverse), 0.5 to 15 pots behind, five menus (one to three sizes,
a raise, a donk bet), and on 7 of 12 spots a twist: rake, ICM, a bounty, a nodelock, bunching or 16-bit storage. Time is iterations times the spot's own seconds an iteration, one clock for the three weights. "One check step": worse by no more
than the 5 iterations between checks (2.5 % after 200).

**Bias:** flops over 0.1 s an iteration on one thread were left out (640 spots, listed in `raw/wide_flop_left_out.txt`, against 212 solved, plus 2 heavy ones solved before the limit), so the flops lean to narrow ranges and shallow stacks: 132 of 213 have half a pot behind.
The heavier flops are covered by the random flops below (67) and the timings (11 % to 16 % saved on ten wide-range flop rows, 1.5 or 3.5 pots behind).

| flop | Target | n | t^3: median saved | time saved | worse | over 10 % worse | worst | t^4: median saved | time saved | worse (one check step) | over 10 % worse | worst |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| all flops | 1 % | 214 | 0.0 % | 5.7 % | 4 (4) | 3 (1.4 %) | 1.33x | 0.0 % | 6.4 % | 13 (13) | 12 (5.6 %) | 1.50x |
| all flops | 0.5 % | 213 | 0.0 % | 6.0 % | 8 (8) | 8 (3.8 %) | 1.33x | 0.0 % | 7.4 % | 20 (17) | 19 (8.9 %) | 2.00x |
| all flops | 0.3 % | 213 | 5.0 % | 6.9 % | 6 (5) | 5 (2.3 %) | 1.50x | 6.7 % | 8.1 % | 17 (16) | 13 (6.1 %) | 1.50x |
| all flops | 0.1 % | 213 | 8.3 % | 8.0 % | 7 (6) | 4 (1.9 %) | 1.25x | 10.0 % | 8.9 % | 14 (10) | 7 (3.3 %) | 1.48x |
| all flops | 0.05 % | 212 | 8.0 % | 8.2 % | 3 (2) | 2 (0.9 %) | 1.38x | 10.0 % | 9.3 % | 8 (4) | 5 (2.4 %) | 1.46x |

| turn | Target | n | t^3: median saved | time saved | worse | over 10 % worse | worst | t^4: median saved | time saved | worse (one check step) | over 10 % worse | worst |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| all turns | 1 % | 551 | 4.8 % | 7.1 % | 11 (9) | 9 (1.6 %) | 1.50x | 6.8 % | 8.9 % | 26 (24) | 22 (4.0 %) | 1.50x |
| all turns | 0.5 % | 551 | 6.8 % | 7.0 % | 5 (3) | 1 (0.2 %) | 1.25x | 8.3 % | 8.9 % | 12 (7) | 8 (1.5 %) | 1.33x |
| all turns | 0.3 % | 551 | 6.7 % | 7.4 % | 9 (6) | 4 (0.7 %) | 1.20x | 8.3 % | 8.9 % | 20 (9) | 9 (1.6 %) | 1.24x |
| all turns | 0.1 % | 551 | 6.9 % | 7.8 % | 12 (5) | 2 (0.4 %) | 1.54x | 8.1 % | 8.8 % | 28 (12) | 8 (1.5 %) | 1.54x |
| all turns | 0.05 % | 550 | 6.5 % | 7.4 % | 16 (3) | 1 (0.2 %) | 1.13x | 7.1 % | 7.3 % | 44 (15) | 8 (1.5 %) | 1.19x |
| all turns | 0.02 % | 192 | 6.4 % | 5.8 % | 10 (5) | 2 (1.0 %) | 1.24x | 6.5 % | 5.2 % | 23 (5) | 5 (2.6 %) | 1.27x |

Flops by stack and by game type; turns by ranges (`node tables.mjs wide flop|turn texture|ranges|spr|menu|twist` prints the rest):

| flop, by spr | Target | n | t^3: median saved | time saved | worse | over 10 % worse | worst | t^4: median saved | time saved | worse (one check step) | over 10 % worse | worst |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0.5 pots | 0.3 % | 132 | 0.0 % | 4.2 % | 6 (5) | 5 (3.8 %) | 1.50x | 0.0 % | 3.9 % | 15 (14) | 13 (9.8 %) | 1.50x |
| 0.5 pots | 0.1 % | 132 | 5.9 % | 6.1 % | 6 (6) | 4 (3.0 %) | 1.25x | 10.0 % | 8.0 % | 10 (8) | 6 (4.5 %) | 1.33x |
| 15 pots | 0.3 % | 16 | 6.9 % | 7.3 % | 0 (0) | 0 (0.0 %) | 1.00x | 9.5 % | 8.7 % | 1 (1) | 0 (0.0 %) | 1.02x |
| 15 pots | 0.1 % | 16 | 8.7 % | 8.5 % | 0 (0) | 0 (0.0 %) | 1.00x | 8.7 % | 9.2 % | 2 (2) | 0 (0.0 %) | 1.02x |
| 1 pots | 0.3 % | 35 | 7.7 % | 6.9 % | 0 (0) | 0 (0.0 %) | 1.00x | 7.7 % | 8.3 % | 1 (1) | 0 (0.0 %) | 1.05x |
| 1 pots | 0.1 % | 35 | 9.1 % | 8.2 % | 1 (0) | 0 (0.0 %) | 1.07x | 10.0 % | 7.6 % | 1 (0) | 1 (2.9 %) | 1.48x |
| 4 pots | 0.3 % | 4 | 7.0 % | 6.0 % | 0 (0) | 0 (0.0 %) | 0.97x | 8.5 % | 6.7 % | 0 (0) | 0 (0.0 %) | 1.00x |
| 4 pots | 0.1 % | 4 | 8.4 % | 5.3 % | 0 (0) | 0 (0.0 %) | 1.00x | 10.1 % | 4.8 % | 1 (0) | 0 (0.0 %) | 1.04x |
| 2 pots | 0.3 % | 21 | 10.0 % | 9.2 % | 0 (0) | 0 (0.0 %) | 1.00x | 11.8 % | 11.1 % | 0 (0) | 0 (0.0 %) | 1.00x |
| 2 pots | 0.1 % | 21 | 9.1 % | 9.0 % | 0 (0) | 0 (0.0 %) | 0.95x | 11.1 % | 10.5 % | 0 (0) | 0 (0.0 %) | 0.94x |
| 8 pots | 0.3 % | 5 | 8.0 % | 9.0 % | 0 (0) | 0 (0.0 %) | 0.94x | 12.0 % | 11.5 % | 0 (0) | 0 (0.0 %) | 0.94x |
| 8 pots | 0.1 % | 5 | 10.0 % | 10.1 % | 0 (0) | 0 (0.0 %) | 0.93x | 14.3 % | 13.6 % | 0 (0) | 0 (0.0 %) | 0.91x |

| flop, by twist | Target | n | t^3: median saved | time saved | worse | over 10 % worse | worst | t^4: median saved | time saved | worse (one check step) | over 10 % worse | worst |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| rake | 0.3 % | 27 | 6.1 % | 6.9 % | 0 (0) | 0 (0.0 %) | 1.00x | 6.7 % | 7.1 % | 1 (1) | 1 (3.7 %) | 1.17x |
| rake | 0.1 % | 27 | 8.3 % | 7.1 % | 0 (0) | 0 (0.0 %) | 1.00x | 11.8 % | 7.6 % | 3 (2) | 1 (3.7 %) | 1.25x |
| plain | 0.3 % | 75 | 6.0 % | 7.0 % | 3 (3) | 3 (4.0 %) | 1.25x | 7.1 % | 8.3 % | 7 (7) | 6 (8.0 %) | 1.25x |
| plain | 0.1 % | 75 | 8.7 % | 8.2 % | 2 (2) | 1 (1.3 %) | 1.11x | 10.3 % | 9.6 % | 3 (3) | 1 (1.3 %) | 1.11x |
| 16bit | 0.3 % | 17 | 7.7 % | 8.3 % | 0 (0) | 0 (0.0 %) | 1.00x | 10.0 % | 10.1 % | 0 (0) | 0 (0.0 %) | 1.00x |
| 16bit | 0.1 % | 17 | 8.7 % | 7.6 % | 1 (1) | 1 (5.9 %) | 1.11x | 10.0 % | 9.5 % | 2 (0) | 2 (11.8 %) | 1.33x |
| nodelock | 0.3 % | 43 | 0.0 % | 4.3 % | 0 (0) | 0 (0.0 %) | 1.00x | 0.0 % | 5.4 % | 1 (1) | 0 (0.0 %) | 1.02x |
| nodelock | 0.1 % | 43 | 5.9 % | 6.9 % | 0 (0) | 0 (0.0 %) | 1.00x | 9.5 % | 8.1 % | 1 (1) | 1 (2.3 %) | 1.13x |
| bounty | 0.3 % | 23 | 7.7 % | 9.7 % | 0 (0) | 0 (0.0 %) | 1.00x | 9.1 % | 11.8 % | 0 (0) | 0 (0.0 %) | 1.00x |
| bounty | 0.1 % | 23 | 5.9 % | 10.0 % | 1 (1) | 1 (4.3 %) | 1.25x | 10.0 % | 13.2 % | 1 (1) | 1 (4.3 %) | 1.25x |
| bunching | 0.3 % | 5 | 0.0 % | 0.0 % | 0 (0) | 0 (0.0 %) | 1.00x | -12.5 % | -6.6 % | 3 (3) | 3 (60.0 %) | 1.20x |
| bunching | 0.1 % | 5 | 0.0 % | 0.0 % | 0 (0) | 0 (0.0 %) | 1.00x | 0.0 % | -2.0 % | 1 (1) | 0 (0.0 %) | 1.08x |
| icm | 0.3 % | 23 | 6.1 % | 6.9 % | 3 (2) | 2 (8.7 %) | 1.50x | 6.7 % | 8.4 % | 5 (4) | 3 (13.0 %) | 1.50x |
| icm | 0.1 % | 23 | 8.7 % | 8.4 % | 3 (2) | 1 (4.3 %) | 1.13x | 10.7 % | 7.0 % | 3 (2) | 1 (4.3 %) | 1.48x |

| turn, by ranges | Target | n | t^3: median saved | time saved | worse | over 10 % worse | worst | t^4: median saved | time saved | worse (one check step) | over 10 % worse | worst |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| condensed v polar | 0.3 % | 65 | 8.9 % | 9.1 % | 0 (0) | 0 (0.0 %) | 1.00x | 11.1 % | 11.0 % | 0 (0) | 0 (0.0 %) | 1.00x |
| condensed v polar | 0.1 % | 65 | 8.8 % | 9.2 % | 0 (0) | 0 (0.0 %) | 1.00x | 9.8 % | 10.9 % | 1 (0) | 0 (0.0 %) | 1.03x |
| capped v wide | 0.3 % | 65 | 6.7 % | 7.7 % | 0 (0) | 0 (0.0 %) | 1.00x | 9.1 % | 8.5 % | 0 (0) | 0 (0.0 %) | 1.00x |
| capped v wide | 0.1 % | 65 | 6.3 % | 5.8 % | 1 (1) | 0 (0.0 %) | 1.02x | 6.5 % | 6.7 % | 1 (0) | 0 (0.0 %) | 1.03x |
| polar v condensed | 0.3 % | 65 | 6.7 % | 5.6 % | 4 (2) | 2 (3.1 %) | 1.20x | 7.4 % | 6.4 % | 7 (3) | 4 (6.2 %) | 1.24x |
| polar v condensed | 0.1 % | 65 | 7.0 % | 6.8 % | 4 (1) | 0 (0.0 %) | 1.10x | 8.2 % | 7.9 % | 5 (2) | 2 (3.1 %) | 1.16x |
| wide v wide | 0.3 % | 79 | 6.8 % | 7.8 % | 0 (0) | 0 (0.0 %) | 1.00x | 10.0 % | 10.0 % | 1 (1) | 0 (0.0 %) | 1.02x |
| wide v wide | 0.1 % | 79 | 7.4 % | 9.5 % | 0 (0) | 0 (0.0 %) | 1.00x | 8.7 % | 10.2 % | 0 (0) | 0 (0.0 %) | 1.00x |
| 3bet pot | 0.3 % | 66 | 6.6 % | 6.4 % | 1 (1) | 0 (0.0 %) | 1.02x | 7.4 % | 7.5 % | 1 (0) | 0 (0.0 %) | 1.04x |
| 3bet pot | 0.1 % | 66 | 6.1 % | 5.5 % | 3 (2) | 1 (1.5 %) | 1.54x | 6.9 % | 6.3 % | 7 (5) | 1 (1.5 %) | 1.54x |
| 4bet pot | 0.3 % | 85 | 5.3 % | 5.3 % | 2 (1) | 1 (1.2 %) | 1.12x | 6.4 % | 5.9 % | 6 (1) | 2 (2.4 %) | 1.13x |
| 4bet pot | 0.1 % | 85 | 6.1 % | 6.0 % | 3 (1) | 0 (0.0 %) | 1.07x | 6.5 % | 6.5 % | 9 (3) | 3 (3.5 %) | 1.21x |
| wide v narrow | 0.3 % | 77 | 6.7 % | 6.9 % | 0 (0) | 0 (0.0 %) | 1.00x | 8.1 % | 8.3 % | 2 (2) | 1 (1.3 %) | 1.20x |
| wide v narrow | 0.1 % | 77 | 7.0 % | 7.0 % | 1 (0) | 1 (1.3 %) | 1.11x | 8.0 % | 8.4 % | 3 (1) | 1 (1.3 %) | 1.16x |
| narrow | 0.3 % | 49 | 6.3 % | 9.8 % | 2 (2) | 1 (2.0 %) | 1.20x | 7.7 % | 11.5 % | 3 (2) | 2 (4.1 %) | 1.20x |
| narrow | 0.1 % | 49 | 7.4 % | 15.0 % | 0 (0) | 0 (0.0 %) | 1.00x | 9.4 % | 16.3 % | 2 (1) | 1 (2.0 %) | 1.11x |

## Random spots

Seeds, so every one can be run again. Boards at random. Rivers and turns: ranges of 4 to 80 % of the combos at random weights, 0.4 to 15 pots behind, 1 to
4 sizes, rake on a quarter, 16-bit storage on about a third. Polar rivers: the best 2-20 % and worst 5-40 % of hands against the middle. Flops: single-raised, 3-bet, 4-bet, condensed and polar ranges, 0.6 to 3 pots behind, one to three sizes.
"Worse (worst)": how many need more iterations than t^2, and the largest ratio.

| Spots | Target | n | t^3: median saved | total saved | worse (worst) | t^4: median saved | total saved | worse (worst) |
|---|---|---|---|---|---|---|---|---|
| random rivers | 1 % | 190 | 0.0 % | 5.2 % | 3 (1.50x) | 0.0 % | 5.5 % | 13 (1.50x) |
| random rivers | 0.5 % | 190 | 0.0 % | 6.0 % | 6 (2.00x) | 3.7 % | 7.6 % | 9 (2.00x) |
| random rivers | 0.3 % | 190 | 5.0 % | 5.9 % | 2 (1.33x) | 6.3 % | 7.1 % | 7 (1.33x) |
| random rivers | 0.1 % | 190 | 5.6 % | 5.6 % | 1 (1.17x) | 7.3 % | 6.8 % | 4 (1.17x) |
| random rivers | 0.05 % | 190 | 5.0 % | 4.4 % | 7 (1.33x) | 6.4 % | 5.0 % | 10 (1.33x) |
| random rivers | 0.02 % | 190 | 4.3 % | 3.9 % | 6 (1.02x) | 4.1 % | 3.4 % | 27 (1.10x) |
| random rivers | 0.01 % | 189 | 3.4 % | 3.7 % | 15 (1.05x) | 2.3 % | 1.5 % | 48 (1.33x) |
| random turns | 1 % | 110 | 4.1 % | 6.0 % | 1 (1.50x) | 7.3 % | 8.0 % | 2 (1.50x) |
| random turns | 0.5 % | 110 | 7.1 % | 6.9 % | 1 (1.50x) | 8.2 % | 8.5 % | 2 (1.50x) |
| random turns | 0.3 % | 110 | 6.7 % | 7.0 % | 1 (1.33x) | 8.8 % | 9.0 % | 1 (1.33x) |
| random turns | 0.1 % | 110 | 6.1 % | 6.0 % | 0 (1.00x) | 7.1 % | 6.9 % | 0 (1.00x) |
| random turns | 0.05 % | 110 | 5.6 % | 5.3 % | 1 (1.04x) | 5.8 % | 5.3 % | 2 (1.08x) |
| polar rivers | 1 % | 2000 | 0.0 % | 7.8 % | 124 (2.00x) | 10.0 % | 9.4 % | 234 (2.50x) |
| polar rivers | 0.5 % | 2000 | 10.0 % | 9.5 % | 137 (2.50x) | 12.5 % | 11.8 % | 239 (2.50x) |
| polar rivers | 0.3 % | 2000 | 11.1 % | 11.0 % | 113 (4.00x) | 15.4 % | 14.6 % | 163 (4.00x) |
| polar rivers | 0.1 % | 2000 | 11.8 % | 11.4 % | 57 (1.63x) | 16.7 % | 15.2 % | 102 (1.78x) |
| polar rivers | 0.05 % | 2000 | 11.2 % | 10.0 % | 154 (1.67x) | 14.6 % | 12.1 % | 235 (1.76x) |
| polar rivers | 0.02 % | 2000 | 8.8 % | 7.4 % | 311 (1.64x) | 11.5 % | 7.4 % | 447 (2.00x) |
| polar rivers | 0.01 % | 2000 | 8.1 % | 5.8 % | 395 (1.75x) | 9.2 % | 3.8 % | 575 (2.17x) |
| flops, srp | 1 % | 17 | 11.1 % | 7.5 % | 0 (1.00x) | 11.1 % | 10.2 % | 0 (1.00x) |
| flops, srp | 0.5 % | 17 | 8.3 % | 9.3 % | 0 (0.93x) | 14.3 % | 13.2 % | 0 (0.92x) |
| flops, srp | 0.3 % | 17 | 10.0 % | 10.0 % | 0 (0.94x) | 13.3 % | 12.7 % | 0 (0.93x) |
| flops, srp | 0.1 % | 17 | 8.7 % | 9.1 % | 0 (0.93x) | 12.0 % | 11.8 % | 0 (0.93x) |
| flops, srp | 0.05 % | 17 | 7.7 % | 7.4 % | 0 (0.95x) | 9.1 % | 8.6 % | 0 (0.95x) |
| flops, 3bet | 1 % | 12 | 8.3 % | 7.9 % | 0 (1.00x) | 8.3 % | 8.6 % | 0 (1.00x) |
| flops, 3bet | 0.5 % | 12 | 5.9 % | 8.0 % | 0 (0.95x) | 11.8 % | 11.1 % | 0 (0.94x) |
| flops, 3bet | 0.3 % | 12 | 9.1 % | 7.7 % | 0 (1.00x) | 9.1 % | 9.3 % | 0 (0.96x) |
| flops, 3bet | 0.1 % | 12 | 8.0 % | 9.5 % | 0 (0.93x) | 10.5 % | 11.3 % | 0 (0.92x) |
| flops, 3bet | 0.05 % | 12 | 6.5 % | 9.3 % | 0 (0.97x) | 7.0 % | 10.3 % | 0 (0.98x) |
| flops, 4bet | 1 % | 11 | 0.0 % | 0.0 % | 0 (1.00x) | 0.0 % | 0.0 % | 0 (1.00x) |
| flops, 4bet | 0.5 % | 11 | 14.3 % | 9.3 % | 0 (1.00x) | 14.3 % | 9.3 % | 0 (1.00x) |
| flops, 4bet | 0.3 % | 11 | 0.0 % | 4.2 % | 0 (1.00x) | 8.3 % | 7.4 % | 0 (1.00x) |
| flops, 4bet | 0.1 % | 11 | 7.1 % | 6.9 % | 0 (1.00x) | 11.1 % | 10.6 % | 0 (0.96x) |
| flops, 4bet | 0.05 % | 11 | 7.7 % | 6.5 % | 0 (1.00x) | 10.0 % | 7.8 % | 1 (1.10x) |
| flops, condensed | 1 % | 10 | 6.9 % | 5.4 % | 0 (1.00x) | 7.4 % | 6.1 % | 0 (1.00x) |
| flops, condensed | 0.5 % | 10 | 6.1 % | 7.4 % | 0 (0.96x) | 10.3 % | 10.3 % | 0 (0.94x) |
| flops, condensed | 0.3 % | 10 | 6.3 % | 6.1 % | 0 (1.00x) | 6.3 % | 6.1 % | 1 (1.05x) |
| flops, condensed | 0.1 % | 10 | 6.3 % | 5.6 % | 0 (1.00x) | 6.3 % | 5.4 % | 1 (1.02x) |
| flops, condensed | 0.05 % | 10 | 5.4 % | 5.2 % | 0 (1.00x) | 4.1 % | 4.0 % | 3 (1.04x) |
| flops, polar | 1 % | 17 | 9.1 % | 7.4 % | 0 (1.00x) | 9.1 % | 8.0 % | 0 (1.00x) |
| flops, polar | 0.5 % | 17 | 6.7 % | 6.5 % | 0 (1.00x) | 6.7 % | 6.1 % | 1 (1.06x) |
| flops, polar | 0.3 % | 17 | 6.3 % | 6.7 % | 0 (1.00x) | 7.7 % | 8.3 % | 0 (1.00x) |
| flops, polar | 0.1 % | 17 | 7.7 % | 7.1 % | 0 (0.97x) | 7.9 % | 7.7 % | 0 (0.97x) |
| flops, polar | 0.05 % | 17 | 6.5 % | 6.2 % | 0 (0.98x) | 5.9 % | 6.1 % | 1 (1.04x) |
| all flops | 1 % | 67 | 8.3 % | 6.5 % | 0 (1.00x) | 8.3 % | 7.5 % | 0 (1.00x) |
| all flops | 0.5 % | 67 | 7.7 % | 7.9 % | 0 (1.00x) | 10.5 % | 9.9 % | 1 (1.06x) |
| all flops | 0.3 % | 67 | 7.1 % | 7.3 % | 0 (1.00x) | 9.5 % | 8.9 % | 1 (1.05x) |
| all flops | 0.1 % | 67 | 7.9 % | 7.7 % | 0 (1.00x) | 10.5 % | 9.1 % | 1 (1.02x) |
| all flops | 0.05 % | 67 | 7.0 % | 7.0 % | 0 (1.00x) | 7.9 % | 7.4 % | 5 (1.10x) |
## Named cases

BTN against BB ranges unless named; pot 1,000, 2,000 behind; "full menu" is six sizes (20 to 200 %) and two raises on rivers, four sizes and two raises on the turn. ICM: 2,500 and
3,500 chips against 1,500 and 6,000 at 50 / 30 / 20 (targets are % of what winning the pot is worth). Rake 5 %, cap 60. Bunching: 8-max folds at 20bb. "Lock mid solve": IP's
answer to a check locked after 100 iterations; "resumed save": saved at 1 %, loaded, continued; "head start": the regrets of the 2,000-stack solve on a 2,400 stack.
Suit twins (iso true / false): the same counts on the reduced and the full tree; the same again with the experimental dead-card rivers on (`raw/dead_rivers.tsv`; on 39 spots of the wide sweep, 115 of 117 rows have the same counts with them on). Iterations, t^2 / t^3 / t^4:

| Case | 1 % | 0.5 % | 0.3 % | 0.1 % | 0.05 % | 0.02 % | 0.01 % |
|---|---|---|---|---|---|---|---|
| flop small | 40 / 40 / 35 | 55 / 50 / 45 | 65 / 60 / 55 | 105 / 90 / 85 | 140 / 125 / 120 |  |  |
| river dry | 30 / 30 / 25 | 45 / 40 / 40 | 60 / 55 / 55 | 105 / 95 / 95 | 165 / 150 / 145 | 280 / 270 / 265 | 410 / 385 / 380 |
| river dry 16bit | 30 / 30 / 25 | 45 / 45 / 40 | 65 / 60 / 60 | 120 / 110 / 105 | 180 / 160 / 155 | 305 / 295 / 290 | 440 / 420 / 420 |
| river dry full menu | 60 / 60 / 55 | 85 / 80 / 75 | 125 / 120 / 120 | 265 / 255 / 250 | 420 / 410 / 410 | 780 / 750 / 765 | 1160 / 1185 / 1185 |
| river flush | 35 / 30 / 30 | 45 / 45 / 40 | 60 / 60 / 55 | 135 / 130 / 130 | 190 / 185 / 185 | 335 / 325 / 325 | 530 / 520 / 540 |
| river flush 16bit | 35 / 30 / 30 | 45 / 45 / 40 | 60 / 60 / 55 | 135 / 130 / 130 | 190 / 185 / 185 | 335 / 325 / 325 | 530 / 520 / 540 |
| river flush full menu | 55 / 50 / 50 | 80 / 75 / 75 | 115 / 110 / 110 | 240 / 230 / 230 | 360 / 345 / 345 | 930 / 890 / 870 | 1330 / 1240 / 1240 |
| river paired | 30 / 30 / 35 | 45 / 45 / 50 | 65 / 65 / 60 | 115 / 110 / 110 | 190 / 185 / 190 | 365 / 360 / 365 | 530 / 520 / 530 |
| river paired 16bit | 30 / 30 / 35 | 45 / 45 / 50 | 65 / 65 / 60 | 115 / 110 / 110 | 190 / 185 / 190 | 365 / 360 / 365 | 530 / 520 / 530 |
| river paired full menu | 60 / 60 / 60 | 95 / 85 / 85 | 130 / 125 / 125 | 360 / 350 / 355 | 570 / 560 / 570 | 1035 / 1010 / 1035 | 1630 / 1595 / 1630 |
| river polar | 25 / 35 / 35 | 60 / 70 / 105 | 105 / 110 / 165 | 280 / 340 / 365 | 530 / 830 / 830 | 1490 / 1965 / 2430 | 3240 / 4025 / 5130 |
| river polar deep | 40 / 40 / 40 | 80 / 80 / 80 | 110 / 115 / 115 | 170 / 170 / 170 | 295 / 230 / 300 | 450 / 600 / 600 | 750 / 1060 / 1300 |
| river narrow | 50 / 45 / 45 | 70 / 70 / 85 | 100 / 100 / 100 | 150 / 155 / 155 | 170 / 170 / 205 | 235 / 230 / 235 | 290 / 255 / 255 |
| river rake | 30 / 30 / 30 | 45 / 40 / 40 | 60 / 55 / 55 | 110 / 100 / 95 | 165 / 160 / 155 | 300 / 290 / 285 | 450 / 440 / 440 |
| river icm | 40 / 40 / 40 | 60 / 55 / 55 | 70 / 65 / 65 | 125 / 115 / 115 | 185 / 175 / 175 | 350 / 355 / 360 | 540 / 520 / 570 |
| river bunching | 30 / 30 / 30 | 45 / 45 / 40 | 60 / 55 / 55 | 110 / 95 / 90 | 160 / 140 / 135 | 270 / 245 / 240 | 390 / 355 / 355 |
| river lock range check | 20 / 25 / 25 | 30 / 30 / 35 | 45 / 40 / 40 | 90 / 85 / 85 | 135 / 125 / 120 | 250 / 245 / 245 | 345 / 345 / 395 |
| river lock mid solve | 10 / 10 / 10 | 15 / 15 / 15 | 25 / 20 / 15 | 40 / 35 / 30 | 60 / 50 / 50 | 105 / 90 / 90 | 155 / 145 / 160 |
| river resumed save | 5 / 5 / 5 | 15 / 10 / 15 | 30 / 25 / 30 | 75 / 65 / 70 | 135 / 120 / 120 | 250 / 240 / 240 | 380 / 355 / 355 |
| river head start | 5 / 5 / 5 | 25 / 30 / 30 | 35 / 40 / 40 | 100 / 105 / 100 | 165 / 175 / 170 | 290 / 305 / 310 | 450 / 470 / 470 |
| turn dry | 50 / 50 / 50 | 90 / 90 / 90 | 120 / 115 / 110 | 215 / 200 / 195 | 310 / 295 / 300 | 510 / 490 / 500 |  |
| turn dry 16bit | 55 / 50 / 50 | 90 / 90 / 75 | 120 / 115 / 110 | 210 / 195 / 190 | 310 / 290 / 295 | 510 / 490 / 500 |  |
| turn wet full menu | 60 / 55 / 55 | 85 / 80 / 80 | 115 / 105 / 100 | 395 / 365 / 350 | 530 / 480 / 460 |  |  |
| turn mono iso true | 40 / 35 / 35 | 55 / 50 / 50 | 70 / 65 / 60 | 125 / 110 / 110 | 180 / 165 / 165 |  |  |
| turn mono iso false | 40 / 35 / 35 | 55 / 50 / 50 | 70 / 65 / 60 | 125 / 110 / 110 | 180 / 165 / 165 |  |  |
| turn narrow 4bet | 35 / 30 / 25 | 50 / 45 / 40 | 60 / 55 / 55 | 105 / 95 / 85 | 130 / 115 / 110 | 185 / 160 / 160 | 230 / 190 / 180 |
| turn nuts or air | 60 / 55 / 50 | 90 / 90 / 85 | 115 / 105 / 100 | 175 / 185 / 195 | 220 / 230 / 230 | 300 / 280 / 295 | 375 / 355 / 410 |
| turn deep | 170 / 160 / 155 | 235 / 215 / 205 | 305 / 280 / 280 | 570 / 550 / 560 | 910 / 910 / 930 |  |  |
| turn shallow | 10 / 10 / 10 | 15 / 15 / 15 | 20 / 15 / 15 | 30 / 25 / 25 | 40 / 35 / 35 | 60 / 55 / 55 |  |
| turn rake | 55 / 50 / 50 | 90 / 85 / 85 | 125 / 115 / 110 | 240 / 225 / 220 | 340 / 320 / 315 |  |  |
| turn icm | 65 / 65 / 65 | 105 / 100 / 100 | 150 / 145 / 145 | 270 / 255 / 245 | 385 / 360 / 355 |  |  |
| turn bunching | 55 / 50 / 50 | 80 / 75 / 75 | 145 / 140 / 135 | 240 / 220 / 215 | 335 / 305 / 300 |  |  |
| turn lock range check | 40 / 40 / 40 | 60 / 55 / 55 | 80 / 75 / 70 | 150 / 145 / 145 | 225 / 220 / 220 |  |  |
| turn lock mid solve | 5 / 5 / 5 | 10 / 10 / 10 | 15 / 15 / 15 | 45 / 45 / 45 | 85 / 85 / 90 |  |  |
| turn resumed save | 5 / 5 / 5 | 40 / 40 / 40 | 70 / 65 / 60 | 165 / 150 / 145 | 260 / 245 / 250 |  |  |
| turn head start | 20 / 25 / 25 | 35 / 40 / 40 | 60 / 60 / 60 | 180 / 140 / 205 | 280 / 240 / 290 |  |  |
## Quality at equal exploitability

Each case solved to a tenth of its tightest target twice, with t^2 and with t^4, as two references (a spot with several equilibria would favour the weight of a single
one). Errors against them relative to t^2's at the same target, medians, the worse of the two references; below 1 is closer to the reference. Value: the game value. Hand EV: mean absolute error over the starting hands. Strategy: total variation over every
decision, weighted by reach.

| Target | Cases | Value error: t^3 | t^4 | Hand EV error: t^3 | t^4 | Strategy distance: t^3 | t^4 |
|---|---|---|---|---|---|---|---|
| 1 % | 36 | 0.97 | 0.94 | 0.94 | 0.96 | 0.97 | 0.98 |
| 0.5 % | 36 | 0.92 | 0.86 | 0.95 | 0.92 | 0.98 | 0.96 |
| 0.3 % | 36 | 0.91 | 0.88 | 0.96 | 0.96 | 0.98 | 0.96 |
| 0.1 % | 36 | 0.86 | 0.74 | 0.98 | 0.95 | 0.98 | 0.95 |
| 0.05 % | 36 | 0.82 | 0.72 | 0.97 | 0.93 | 0.96 | 0.93 |
| 0.02 % | 24 | 0.82 | 0.75 | 0.93 | 0.87 | 0.96 | 0.92 |
| 0.01 % | 21 | 0.75 | 0.58 | 0.94 | 0.87 | 0.96 | 0.93 |
Exceptions (hand EV error over 1.5 times t^2's and over 0.1 % of the pot): the polar river with t^3 at 0.5 and 0.3 % and with t^4 at 0.1 %, the narrow river with
t^4 at 0.3 % (1.23 against 0.81 % of the pot) and 0.1 % (0.87 against 0.54). At equal exploitability these are other mixes, not weaker ones.

## Head starts

A head start (`warm::carry`) takes the old solve's regrets and no averages, and the regrets do not depend on the weight. So it should use the weight a cold solve of that spot
uses: no special case is needed. 10 boards x 5 edits (stack x 0.7, 1.2, 1.8, other sizes, one more size):

| Street | Start | Target | n | t^2, median iterations | t^3 | t^4 | t^3 worse than t^2 | t^4 worse than t^2 |
|---|---|---|---|---|---|---|---|---|
| river | cold | 0.5 % | 25 | 50 | 50 | 45 | 0 | 0 |
| river | cold | 0.3 % | 25 | 70 | 65 | 60 | 0 | 0 |
| river | cold | 0.1 % | 25 | 135 | 135 | 130 | 0 | 0 |
| river | cold | 0.05 % | 25 | 230 | 215 | 215 | 2 | 4 |
| river | head | 0.5 % | 25 | 20 | 20 | 20 | 1 | 4 |
| river | head | 0.3 % | 25 | 35 | 35 | 35 | 1 | 1 |
| river | head | 0.1 % | 25 | 95 | 90 | 90 | 1 | 1 |
| river | head | 0.05 % | 25 | 165 | 165 | 165 | 4 | 11 |
| turn | cold | 0.5 % | 25 | 75 | 70 | 65 | 0 | 0 |
| turn | cold | 0.3 % | 25 | 100 | 90 | 90 | 0 | 0 |
| turn | cold | 0.1 % | 25 | 175 | 165 | 165 | 0 | 0 |
| turn | cold | 0.05 % | 25 | 270 | 255 | 250 | 1 | 2 |
| turn | head | 0.5 % | 25 | 40 | 40 | 35 | 0 | 0 |
| turn | head | 0.3 % | 25 | 60 | 60 | 55 | 0 | 0 |
| turn | head | 0.1 % | 25 | 130 | 120 | 120 | 0 | 0 |
| turn | head | 0.05 % | 25 | 220 | 220 | 225 | 3 | 7 |
## 3-way (CPU engine)

Largest best-response gain, % of the pot; random ranges, chip EV, no ante (`examples/gpu3_common`). Iterations t^2 / t^3 / t^4:

| Spot | 0.5 % | 0.3 % | 0.1 % | 0.05 % | 0.02 % |
|---|---|---|---|---|---|
| ranges and board of the bench: river | 110 / 105 / 105 | 145 / 135 / 130 | 285 / 265 / 260 | 450 / 440 / 440 | 780 / 765 / 780 |
| ranges and board of the bench: river_growing | 130 / 125 / 120 | 165 / 150 / 145 | 325 / 300 / 290 | 510 / 470 / 460 | 950 / 930 / 910 |
| ranges and board of the bench: river_big | 175 / 165 / 160 | 250 / 245 / 245 | 470 / 450 / 440 | 690 / 675 / 705 | 1270 / 1270 / 1300 |
| ranges and board of the bench: turn_mid | 40 / 40 / 40 | 55 / 50 / 50 | 95 / 85 / 80 | 135 / 125 / 120 | 230 / 215 / 215 |
| turn Qh9c5d2s | 40 / 40 / 40 | 55 / 50 / 50 | 95 / 85 / 80 | 135 / 125 / 120 | 230 / 215 / 215 |
| turn Kh7d2c5s | 40 / 40 / 35 | 55 / 50 / 45 | 90 / 80 / 75 | 125 / 115 / 115 | 205 / 190 / 190 |
| turn AhKdQcJs | 45 / 40 / 45 | 60 / 55 / 55 | 125 / 120 / 115 | 180 / 170 / 170 | 300 / 290 / 295 |
| turn 9h8d7c2s | 40 / 35 / 35 | 50 / 45 / 40 | 85 / 75 / 75 | 120 / 110 / 105 | 195 / 185 / 185 |
| turn Ks7s2h4s | 40 / 35 / 35 | 50 / 45 / 40 | 85 / 75 / 70 | 120 / 110 / 105 | 195 / 180 / 180 |
| turn As9s4h9d | 45 / 45 / 40 | 55 / 50 / 50 | 95 / 90 / 85 | 140 / 130 / 125 | 225 / 210 / 205 |
| turn Ks7s2s3d | 40 / 35 / 35 | 50 / 45 / 40 | 80 / 75 / 70 | 120 / 110 / 105 | 195 / 185 / 180 |
| turn KhKd7c7s | 60 / 60 / 55 | 75 / 70 / 70 | 135 / 125 / 120 | 195 / 180 / 180 | 315 / 305 / 315 |
| turn 4h4d2cAs | 40 / 35 / 35 | 50 / 45 / 45 | 90 / 85 / 80 | 140 / 130 / 130 | 230 / 220 / 220 |
| turn QsJs7d8c | 40 / 35 / 35 | 50 / 45 / 45 | 85 / 75 / 75 | 120 / 110 / 105 | 195 / 180 / 180 |
| turn 6s5s4d2h | 40 / 35 / 35 | 50 / 45 / 40 | 85 / 75 / 75 | 125 / 120 / 115 | 205 / 195 / 190 |
| turn Jh8d5cTc | 40 / 35 / 30 | 50 / 40 / 40 | 85 / 75 / 70 | 120 / 110 / 105 | 195 / 180 / 175 |
| river Kh7d2c5s9h | 105 / 100 / 105 | 140 / 130 / 130 | 295 / 280 / 275 | 450 / 430 / 430 | 850 / 830 / 830 |
| river QsJs7d8c2s | 95 / 85 / 85 | 180 / 170 / 165 | 315 / 285 / 275 | 470 / 420 / 410 | 830 / 735 / 735 |
| river 9h9d4c4s2d | 95 / 90 / 90 | 125 / 115 / 110 | 275 / 270 / 275 | 420 / 400 / 395 | 810 / 780 / 765 |
| river As8s3sKd4c | 130 / 125 / 125 | 165 / 155 / 155 | 300 / 280 / 270 | 440 / 410 / 410 | 765 / 735 / 750 |
| river Th6d2c9h8d | 140 / 130 / 130 | 180 / 170 / 165 | 375 / 360 / 355 | 570 / 520 / 500 | 970 / 890 / 850 |
| river AhKdQcJs2h | 50 / 45 / 45 | 60 / 55 / 55 | 115 / 110 / 105 | 185 / 180 / 180 | 350 / 325 / 320 |

t^4 saves 7 to 20 % of the iterations on the turns at 0.3 and 0.1 %, less on rivers, and is nowhere over 10 % worse here. **3-way flops are unmeasured**: the bench flop did not finish in 35 minutes. One set of ranges for all turns.

## Time

16 virtual cores of an AMD EPYC 9654, `../gpu_cloud_averaging_fast` (raw, machine, load), 3 to 40 repeats, the order rotated and reversed. Iterating only, exploitability checks
apart. "General kernel" is t^2 through the walk the first study's t^3 and t^4 ran in.

| Spot | Storage | Target | Repeats | t^2: iterations, s | t^3 | t^4 | Time saved, t^3 | t^4 (smallest to largest repeat) | s per iteration, t^4 / t^2 | general kernel / fast loop, t^2 |
|---|---|---|---|---|---|---|---|---|---|---|
| flop:Kh7d2c | f32 | 0.3 % | 5 | 125, 11.9 | 115, 11.0 | 110, 10.6 | 7.9 % | 10.7 % (9.9 to 11.8) | 1.009 | 1.118 |
| flop:Kh7d2c | 16-bit | 0.3 % | 5 | 130, 23.3 | 115, 20.6 | 115, 20.5 | 11.4 % | 12.0 % (11.1 to 12.1) | 0.996 | 1.053 |
| flop:QsJs7d | f32 | 0.3 % | 5 | 100, 5.84 | 90, 5.24 | 85, 5.04 | 9.5 % | 14.2 % (12.5 to 15.0) | 1.014 | 1.110 |
| flop:QsJs7d | 16-bit | 0.3 % | 5 | 95, 10.4 | 85, 9.31 | 85, 9.20 | 11.2 % | 11.5 % (8.9 to 12.4) | 0.988 | 1.055 |
| flop:9s7s4s | f32 | 0.3 % | 5 | 120, 3.52 | 105, 3.10 | 100, 2.99 | 11.7 % | 15.1 % (13.8 to 16.1) | 1.020 | 1.099 |
| flop:9s7s4s | 16-bit | 0.3 % | 5 | 120, 6.63 | 105, 5.74 | 100, 5.58 | 12.0 % | 15.7 % (14.8 to 17.6) | 1.010 | 1.040 |
| flop:KhKd7c | f32 | 0.3 % | 5 | 135, 7.98 | 120, 7.12 | 115, 6.87 | 10.8 % | 14.2 % (13.7 to 14.5) | 1.011 | 1.122 |
| flop:KhKd7c | 16-bit | 0.3 % | 5 | 135, 15.1 | 120, 13.3 | 115, 12.8 | 11.0 % | 14.5 % (10.5 to 15.3) | 1.001 | 1.048 |
| river:Kh7d2c5s9h | f32 | 0.3 % | 40 | 60, 0.00358 | 55, 0.00328 | 55, 0.00328 | 8.5 % | 8.5 % (5.0 to 11.7) | 0.998 | 1.110 |
| river:Kh7d2c5s9h | 16-bit | 0.3 % | 40 | 65, 0.00848 | 60, 0.00788 | 60, 0.00791 | 7.0 % | 6.7 % (6.1 to 7.5) | 1.011 | 1.047 |
| river:QsJs7d8c2s | f32 | 0.3 % | 40 | 60, 0.00365 | 60, 0.00365 | 55, 0.00334 | 0.3 % | 8.5 % (7.1 to 9.4) | 0.998 | 1.115 |
| river:QsJs7d8c2s | 16-bit | 0.3 % | 40 | 60, 0.00785 | 60, 0.00790 | 55, 0.00727 | -0.6 % | 7.4 % (7.1 to 7.9) | 1.010 | 1.056 |
| river:9h9d4c4s2d | f32 | 0.3 % | 40 | 65, 0.00421 | 65, 0.00421 | 60, 0.00388 | 0.0 % | 7.7 % (7.0 to 8.3) | 0.998 | 1.109 |
| river:9h9d4c4s2d | 16-bit | 0.3 % | 40 | 65, 0.00904 | 65, 0.00907 | 60, 0.00836 | -0.3 % | 7.5 % (7.1 to 8.1) | 1.002 | 1.051 |
| menu:Kh7d2c5s9h | f32 | 0.3 % | 40 | 75, 0.0126 | 70, 0.0118 | 70, 0.0118 | 6.4 % | 6.3 % (5.6 to 12.4) | 1.004 | 1.111 |
| menu:Kh7d2c5s9h | 16-bit | 0.3 % | 40 | 75, 0.0286 | 70, 0.0267 | 70, 0.0270 | 5.9 % | 5.3 % (-1.4 to 8.8) | 1.011 | 1.045 |
| short:Kh7d2c | f32 | 0.3 % | 5 | 65, 2.96 | 60, 2.71 | 55, 2.52 | 7.7 % | 14.7 % (13.5 to 15.9) | 1.006 | 1.091 |
| short:Kh7d2c | 16-bit | 0.3 % | 5 | 65, 4.99 | 60, 4.66 | 55, 4.25 | 7.0 % | 15.1 % (12.5 to 16.6) | 1.007 | 1.068 |
| short:QsJs7d | f32 | 0.3 % | 5 | 50, 1.45 | 45, 1.31 | 45, 1.31 | 9.8 % | 9.7 % (6.5 to 11.9) | 1.006 | 1.095 |
| short:QsJs7d | 16-bit | 0.3 % | 5 | 50, 2.44 | 45, 2.20 | 45, 2.25 | 9.5 % | 8.9 % (7.1 to 10.1) | 1.024 | 1.057 |
| short:9s7s4s | f32 | 0.3 % | 5 | 40, 0.609 | 40, 0.608 | 35, 0.534 | 0.1 % | 12.2 % (10.1 to 13.4) | 1.003 | 1.081 |
| short:9s7s4s | 16-bit | 0.3 % | 5 | 40, 0.993 | 40, 1.00 | 35, 0.868 | -0.8 % | 12.4 % (9.9 to 13.7) | 0.999 | 1.056 |
| short:KhKd7c | f32 | 0.3 % | 5 | 50, 1.44 | 45, 1.30 | 45, 1.29 | 9.9 % | 10.4 % (9.6 to 11.7) | 0.997 | 1.069 |
| short:KhKd7c | 16-bit | 0.3 % | 5 | 50, 2.41 | 45, 2.18 | 45, 2.17 | 9.2 % | 10.2 % (6.6 to 10.9) | 0.999 | 1.040 |
| turn:Kh7d2c5s | f32 | 0.3 % | 10 | 120, 0.283 | 115, 0.271 | 110, 0.259 | 4.2 % | 8.3 % (7.8 to 17.9) | 1.000 | 1.086 |
| turn:Kh7d2c5s | 16-bit | 0.3 % | 10 | 120, 0.521 | 115, 0.503 | 110, 0.483 | 3.4 % | 7.3 % (-4.2 to 10.2) | 1.011 | 1.041 |
| turn:QsJs7d8c | f32 | 0.3 % | 10 | 90, 0.211 | 80, 0.188 | 80, 0.188 | 10.7 % | 10.7 % (7.2 to 13.1) | 1.000 | 1.095 |
| turn:QsJs7d8c | 16-bit | 0.3 % | 10 | 90, 0.377 | 80, 0.336 | 80, 0.339 | 10.8 % | 10.0 % (9.2 to 13.2) | 1.011 | 1.047 |
| turn:9s7s4s2s | f32 | 0.3 % | 10 | 115, 0.145 | 105, 0.133 | 105, 0.133 | 8.2 % | 8.1 % (6.8 to 9.2) | 1.006 | 1.079 |
| turn:9s7s4s2s | 16-bit | 0.3 % | 10 | 115, 0.256 | 105, 0.236 | 105, 0.238 | 7.7 % | 8.1 % (5.5 to 9.0) | 1.018 | 1.049 |
| turn:KhKd7c7s | f32 | 0.3 % | 10 | 105, 0.132 | 100, 0.126 | 95, 0.121 | 4.8 % | 8.6 % (8.2 to 10.6) | 1.012 | 1.089 |
| turn:KhKd7c7s | 16-bit | 0.3 % | 10 | 120, 0.273 | 115, 0.263 | 115, 0.264 | 3.8 % | 3.4 % (0.8 to 6.3) | 1.009 | 1.049 |
| menu:Kh7d2c5s | f32 | 0.3 % | 10 | 145, 0.976 | 135, 0.910 | 135, 0.910 | 6.4 % | 6.7 % (6.0 to 9.2) | 1.001 | 1.093 |
| menu:Kh7d2c5s | 16-bit | 0.3 % | 10 | 125, 1.62 | 120, 1.56 | 120, 1.55 | 3.5 % | 4.2 % (-3.6 to 6.1) | 0.998 | 1.041 |
| turn:Kh7d2c5s | f32 | 0.05 % | 6 | 310, 0.715 | 295, 0.680 | 300, 0.691 | 4.7 % | 3.3 % (3.2 to 3.5) | 0.999 | 1.099 |
| turn:Kh7d2c5s | 16-bit | 0.05 % | 6 | 310, 1.35 | 290, 1.27 | 295, 1.29 | 6.4 % | 4.1 % (-3.5 to 6.0) | 1.004 | 1.046 |
| turn:QsJs7d8c | f32 | 0.05 % | 6 | 235, 0.522 | 225, 0.501 | 225, 0.501 | 3.9 % | 4.0 % (3.0 to 13.7) | 1.004 | 1.103 |
| turn:QsJs7d8c | 16-bit | 0.05 % | 6 | 240, 1.01 | 225, 0.950 | 225, 0.944 | 6.2 % | 6.0 % (4.6 to 8.4) | 0.996 | 1.038 |
| wide:Ks7s2h | f32 | 0.3 % | 3 | 90, 10.8 | 80, 9.53 | 80, 9.61 | 10.9 % | 10.8 % (9.7 to 12.0) | 1.003 | 1.111 |
| wide:Ks7s2h | 16-bit | 0.3 % | 3 | 85, 18.5 | 75, 16.4 | 75, 16.3 | 11.1 % | 11.2 % (10.5 to 11.7) | 1.004 | 1.061 |

| Kind | Target | Rows | Iterations saved: t^3 | t^4 | Time saved: t^3 | t^4 | s per iteration, t^4 / t^2 | general / fast |
|---|---|---|---|---|---|---|---|---|
| flop | 0.3 % | 8 | 11.1 % | 14.8 % | 11.1 % | 14.2 % | 1.009 | 1.077 |
| river | 0.3 % | 6 | 0.0 % | 8.0 % | 0.1 % | 7.6 % | 1.000 | 1.083 |
| menu | 0.3 % | 4 | 6.7 % | 6.7 % | 6.2 % | 5.8 % | 1.003 | 1.069 |
| short | 0.3 % | 8 | 8.8 % | 11.3 % | 8.5 % | 11.3 % | 1.004 | 1.069 |
| turn | 0.3 % | 8 | 6.7 % | 8.7 % | 6.2 % | 8.2 % | 1.010 | 1.064 |
| turn | 0.05 % | 4 | 5.5 % | 4.5 % | 5.4 % | 4.0 % | 1.001 | 1.073 |
| wide | 0.3 % | 2 | 11.4 % | 11.4 % | 11.0 % | 11.0 % | 1.004 | 1.086 |

| The default to 0.3 % | Runs each | Iterations before / after | s before | s after | after / before |
|---|---|---|---|---|---|
| river_srp | 8 | 60 / 60 | 0.003600 | 0.003600 | 1.000 |
| turn_srp | 8 | 120 / 120 | 0.2837 | 0.2834 | 0.999 |
| flop_small | 8 | 125 / 125 | 12.21 | 11.99 | 0.982 |
## What was built

- **Fast loop** (`averaging.rs`, `fast::walk` unchanged): f32, 16-bit and `compact_avg` rows. The weight is one factor on the strategy sums. `compact` and `low_memory` keep no
  sums: no averaging weight applies there and `dcfr-g3` / `dcfr-g4` are refused with them (their `dcfr+` answers with the last iterate; with sums, `compact_avg`, it already averages with t^4).
- **No silent mixing.** The game remembers the exponent its sums were built with (`Game::averaging`; in a save only when it is not 2, so a default flop or river file is unchanged and a default turn's says 4; a
  file without it means 2). Continuing under another one starts the averages again, as a nodelock change does. A 3-way save is refused under another weight. The run report names `cfr_variant` when one was asked for, and when the automatic choice is not t^2.
- **GPU**: the kernels take the factor as a number, so no shader changed: heads-up Metal, CubeCL and the CPU+GPU split, and the 3-way kernels.
- **Choice**: `cfr_variant` (`postflop_solve`), `algorithm` (`postflop_solve_multiway`), "Averaging" in the app's postflop form. No choice, or `auto`, is t^4 for a start on the turn and t^2 otherwise; `CfrVariant::automatic` is the one place that decides.
- **Who uses which weight.** `postflop_solve` and everything built on it (patterns and packs on turn boards, best sizes, My hands, nodelock re-solves, ladders, WHY, head starts, `theta tune`, the CLI, the app): the automatic choice, by the board the solve starts from.
  t^2 always: flop reports (the trees start on the flop), `postflop_solve_multiway`, Play's exact turn and river re-solves, realization and the leaf-net data (flops), theta-check, Pio's algorithms (their own averages). Play's turns are the one 2-way start on
  the turn left out: they solve against a clock with the played line locked, which was not measured.
- **The time estimate** still counts a turn's iterations as under t^2 (120 to 0.3 %), about 9 % long and well inside its ±50 %; Fast mode's choice of a simpler tree reads it, so it was left alone.

## Checks

- Fast loop = general kernel, bit for bit, f32 and 16-bit, river and turn; agrees with the independent f64 walk; the sums hold `sum (u/T)^g` as claimed.
- The default before turns changed: 20 of 20 `scripts/same-bits.sh` cases identical to main (run before the GPU, app and `auto` changes; those leave the CPU path of a default solve alone), and the same speed (table above).
- Precision: the factor stays below 1 to a million iterations; at 6,000 iterations all numbers are finite in f32 and 16 bits and the answer still improves. The sums are smaller than t^2's (about T/5 against T/3), so no new overflow.
- CubeCL on Mesa lavapipe: heads-up t^3 and t^4 within 1.6e-4 of the CPU's rows after two iterations (`gpu_kernels_use_the_weight`). **The 3-way CubeCL test was skipped there** (the driver breaks the double-float sums).
- Metal: type-checked for macOS only. **Never run.**

## Not checked

- Metal and WARP. NVIDIA: `REVIEW.md`.
- Full flop menus as large as GTO Wizard's; flops with ICM, rake, bunching or nodelocks; 3-way with ICM, bunching or nodelocks.
- Exploitability with a trusted read (only that the weight is kept); incentives; frozen hands.
- 3-way flops. Range edits as head starts (refused today). One set of ranges for head starts. The reading of why polar rivers lose is not tested.
- `dcfr` chosen explicitly refuses the compact storage, where no choice falls back to `dcfr+`: a tree that only fits in compact needs "Automatic".

## Mac commands owed

```
export THETA_GPU_TEST=1
cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- averaging gpu3_matches_the_cpu_river gpu_split gpu_subtree gpu::tests --nocapture --test-threads 1
```

Expect: `gpu_kernels_use_the_weight` lists metal, metal-subtree or their names, cubecl and both:0.3 / both:0.5, none skipped; `gpu3_matches_the_cpu_river_under_other_averaging_weights` runs. Then the timings, on a quiet Mac:
`cargo run --release -p theta-postflop --example averaging_bench -- time flop:Kh7d2c,turn:Kh7d2c5s 5 0.3`.

## Merging with the GPU speed work (`theta-gpu-speed-1224`)

`gpu_cubecl/flat.rs` there is a second walk, but it takes the factor as a number (`c.gamma`), so **the shader needs no change**. What must be right is what the host passes. A trial merge conflicts in two
files and both conflicts sit on it; taking that branch's side compiles and silently puts every solve on that kernel back to t^2 while the game says t^4:

1. `gpu_cubecl.rs`, the end of `with_options`: `CubeclSolver { ... }` keeps `averaging: game.averaging()` (that branch drops `proof`; its side otherwise).
2. `gpu_cubecl.rs`, `launch`: `let gamma = crate::solver::averaging::factor(self.iteration, self.averaging);`, not `r * r` (merges without a conflict today; check it).
3. `gpu_subtree.rs`, `params`: no `let gamma = { let r = prev / t; ... }` after the merge. Keep `averaging::factor(t, self.averaging)` at its top, before `t` becomes an f64, and that branch's `first: 0` in place of `pad: 0`.
4. Any new solver struct or launch path (a tiered cut, a split) takes its factor from `averaging::factor` or `dcfr_discounts(t, game.averaging())`.

Then `gpu_kernels_use_the_weight` must run with the flat walk on (its sums are off by a factor under a wrong weight) and `turn_default_weight` on CUDA.

## What changed in the first study's paper


| Statement | Now |
|---|---|
| "Never more iterations" | True of its 108 runs only; see "Where it is worse" |
| Time: "we have not timed the larger exponents in the fast loop" | Timed: the time saved equals the iterations saved |
| More bet sizes: "may benefit less" | Not seen: four sizes and two raises saved 7 % (turn, 0.3 %), a three-size flop 11 %, about the same as one size |
| Limits: simple trees, one pair of ranges | Tested here; polar and narrow rivers can be worse |
| Limits: ICM, rake, nodelocks, 3-way | Tested on rivers and turns (3-way: also a small turn): like the plain spots down to 0.1 % |
| Limits: other accuracies | 1 % to 0.01 %: the saving fades below 0.05 % and rivers can lose there |
| Limits: same exploitability, not same strategy | Compared: usually slightly closer to a tight reference |

## Reproduce

`averaging_bench` (its header lists the modes), `scripts/gpu-cloud/averaging_fast.sh` and `averaging_flops.sh`; `node tables.mjs cases|quality|spots|starts|times DIR` prints the tables. Raw: one TSV per run in `raw/`,
`../gpu_cloud_averaging_fast/raw` and `../gpu_cloud_averaging_flops/raw`. **Ante structure:** none anywhere; the pot is dead money. Chip EV unless a case says ICM. Two rented machines: $0.86 and $0.49 (rate times minutes).
