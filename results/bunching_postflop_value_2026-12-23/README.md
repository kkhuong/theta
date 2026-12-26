# Does postflop bunching change the solution enough to be worth 6x? (Theta's own solves, 2026-12-23)

Branch `theta-cloud-bunching-postflop-1223`, based on origin/main (it contains origin/theta-auto-sizing). Code:
`crates/theta-postflop/examples/bunching_value.rs`. Raw JSON: the `*.json` files beside this README (one per spot;
`*_marginal.json` = the cheaper model, below). All numbers are Theta's own solves, not GTO Wizard's.

## Answer

**Ignoring the bunching effect is not free, and it is far above the 0.1 % of the pot line on every spot**: a player who
plays the no-bunching strategy in the bunched game, against an opponent who best-responds, loses 0.04 to 0.26 bb, which
is 0.7 % to 3.7 % of the pot. But **the 6x cost is not needed**: the `marginal` bunching model gives the same answer
(same EV to 0.008 bb, same loss to 0.01 bb) at 1.0 to 1.1x the time of a no-bunching solve (2 spots measured). So the
speed work on the `separable` model matters little for flop roots; make `marginal` the cheap path (USAGE.md already
recommends it for flop roots) rather than keep 6x as the cost of bunching. No default was changed.

What this does not say: if both players ignore bunching, nobody loses anything (EV moves 0.001 to 0.003 bb, table 2,
last column). The loss is the exploitability against someone who knows the card removal, the usual solver measure.

## Settings (all spots)

- 8-max, 100bb, chip EV, **no ante** (blinds and the open only; BB 1bb, SB 0.5bb), 1bb = 10 chips. BTN opens to 2.5bb, BB calls
  (U8..CO fold; SB folds facing the open). Pot 5.5bb (55 chips), effective stack 97.5bb (975 chips). OOP = BB, IP = BTN.
- Spot 4 (3-bet pot): BB 3-bets to 11bb, BTN calls; pot 22.5bb, stack 89bb. Ranges are the `tree_study` study ranges
  (BB 3-bet `TT+,AJs+,KQs,AQo+,A5s-A2s,KTs-KJs,QTs+,JTs,T9s,98s,87s,76s,65s`; BTN call `77-QQ,A9s-AQs,KTs+,QTs+,JTs,T9s,98s,87s,AJo-AQo,KQo`).
  The folded players' ranges are the same default 8-max table as in the single-raised pot (an approximation: nobody
  who folded to the open knew about the 3-bet).
- SRP ranges (the quality suite's `bunching_srp_Kh7d2c`): BB `99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o`, BTN `22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo`.
- Bet sizes (the quality suite spot's, both players): flop bet 33 %, turn and river bet 75 %, raises all-in only, an
  all-in always offered, cap 4, bets in hundredths of a chip. Built suit-isomorphic, f32 storage, DCFR, CPU.
- Bunching: `{"default":"8max","in_pot":["BTN","BB"],"depth_bb":100}`: method `separable` (the API's default; counting
  auto, exact for 3 folded players, 4M sampled deals beyond), folded seats U8 U7 LJ HJ CO SB. Second run `method: marginal`.
- Accuracy: both solves of every spot stop at the first check (every 10 iterations) with exploitability at most 0.3 % of
  the pot, at most 1000 iterations (none came close). Final exploitability 0.28 to 0.29 % of the pot everywhere.
- Machine: 4 cores x86 Linux cloud container, no GPU, release build, rayon default threads. Not the Mac the 6.2x was
  measured on, so timings are comparable between rows, not with that README.

## Table 1: EV per player in bb (EV of the whole hand from the flop, incl. the pot share), both ways

| spot | pot bb | OOP EV no bunching | OOP EV bunching | OOP diff bb (% pot) | IP EV no bunching | IP EV bunching | IP diff bb (% pot) |
|---|---|---|---|---|---|---|---|
| 3bp_Kh7d2c | 22.5 | 14.101 | 15.008 | +0.907 (+4.03%) | 8.399 | 7.493 | -0.906 (-4.03%) |
| srp_6s5s4d | 5.5 | 2.539 | 2.495 | -0.044 (-0.80%) | 2.961 | 3.005 | +0.044 (+0.80%) |
| srp_8d8c3h | 5.5 | 2.411 | 2.373 | -0.038 (-0.69%) | 3.089 | 3.127 | +0.038 (+0.69%) |
| srp_Kh7d2c | 5.5 | 1.390 | 1.318 | -0.072 (-1.31%) | 4.110 | 4.182 | +0.072 (+1.31%) |

With bunching the two EVs sum to the pot (55.00 chips; 225.0 in the 3-bet pot) to within 0.01 chips, so the zero-sum reading holds: the difference
moves from one player to the other. BB (OOP) loses 0.7 to 1.3 % of the pot to bunching in the single-raised pots; in the
3-bet pot OOP (the 3-bettor) gains 4 % of the pot.

## Table 2: cross-exploitation (the number that answers the question)

Method (the lock-and-best-response measure of `tree_study`, no solving): nodelock the no-bunching strategy of one player at
every decision (85k decisions, every runout) in the bunched game, measure the other player's exact best response, subtract
the same best response against that player's own bunched equilibrium strategy. Constant sum, so the opponent's gain is
this player's EV loss. Noise band = the bunched solve's own best-response gap per player (a bound on non-convergence).

| spot | OOP ignores bunching: loses bb (% pot) | IP ignores bunching: loses bb (% pot) | noise band bb (OOP, IP) | both play no-bunching strategy: EV change bb (OOP, IP) |
|---|---|---|---|---|
| 3bp_Kh7d2c | 0.262 (1.16%) | 0.143 (0.63%) | 0.053, 0.076 | -0.0025, +0.0025 |
| srp_6s5s4d | 0.114 (2.07%) | 0.206 (3.75%) | 0.013, 0.018 | -0.0009, +0.0009 |
| srp_8d8c3h | 0.074 (1.35%) | 0.196 (3.57%) | 0.011, 0.020 | -0.0006, +0.0005 |
| srp_Kh7d2c | 0.037 (0.67%) | 0.071 (1.30%) | 0.015, 0.017 | -0.0015, +0.0015 |

Loss per player is 2 to 10 times the noise band in the single-raised pots (smallest: Kh7d2c OOP, 0.037 vs 0.015 bb) and
2 to 3 times in the 3-bet pot (IP 0.143 vs 0.076). A 0.1 % of pot line is 0.0055 bb (SRP) and 0.0225 bb (3-bet pot).

## Table 3: solve time and iterations

| spot | no bunching: iterations, exploitability % pot, solve s (iterations + checks) | bunching: iterations, exploitability % pot, solve s (iterations + checks) | ratio per solve | ratio per iteration |
|---|---|---|---|---|
| 3bp_Kh7d2c | 140, 0.286, 16 + 1 | 130, 0.286, 81 + 26 | 6.12x | 5.45x |
| srp_6s5s4d | 280, 0.288, 70 + 6 | 270, 0.283, 291 + 104 | 5.20x | 4.33x |
| srp_8d8c3h | 300, 0.287, 68 + 6 | 300, 0.285, 354 + 131 | 6.56x | 5.21x |
| srp_Kh7d2c | 220, 0.292, 101 + 10 | 210, 0.289, 351 + 134 | 4.40x | 3.66x |

Solve s = iterations alone + the exploitability checks (every 10 iterations; with bunching a check costs about 10x a
no-bunching check). Ratio per iteration is the quiet-timings measure (3.7x to 5.5x here, 6.2x on the M3 Pro); ratio per solve includes checks.
Iteration counts are about the same both ways (bunching does not slow convergence).

## Table 4: the cheaper model (`marginal`), two spots

| spot | no bunching s | separable s | marginal s | marginal / no bunching | OOP, IP EV bunching bb: separable | marginal | OOP, IP loss bb: separable | marginal |
|---|---|---|---|---|---|---|---|---|
| srp_6s5s4d | 87 + 8 | 291 + 104 | 90 + 18 | 1.13x | 2.495, 3.005 | 2.487, 3.012 | 0.114, 0.206 | 0.114, 0.197 |
| srp_Kh7d2c | 93 + 8 | 351 + 134 | 90 + 18 | 1.06x | 1.3176, 4.1825 | 1.3175, 4.1816 | 0.037, 0.071 | 0.036, 0.067 |

(seconds: iterations + checks; the no-bunching column is the repeat run in the marginal job.) Not run for 8d8c3h or the 3-bet pot.

## Poker reading (Theta's own solves)

- **Who pays.** In a single-raised pot BB (the caller, OOP) loses 0.04 to 0.07 bb of EV to the bunching effect and BTN gains it.
  The folded hands are weaker than random, so the deck holds slightly more high cards and fewer low ones than
  a random deck: that moves equity between two ranges whose strength is made of different cards. This is the mechanism
  to expect; the solves only show the sizes. It is largest on K-high (BB 0.072 bb), then 6s5s4d (0.044 bb) and the paired board (0.038 bb).
- **Which boards hurt most to ignore.** The low connected two-tone board 6s5s4d (OOP loses 2.1 %, IP 3.7 % of the pot) and the paired board
  8d8c3h (1.4 % / 3.6 %) cost the most, Kh7d2c (0.7 % / 1.3 %) the least. The 3-bet pot costs 1.2 % (BB) and 0.6 % (BTN).
  On 6s5s4d and 8d8c3h the lost EV sits in the calling and folding frequencies of the hands that make the most of
  the dead cards (IP's JTs, QTs, JTo, QTo call OOP's b33 lead 84-90 % of the time without bunching and 98-99 % with it on 6s5s4d; on 8d8c3h OOP's 76o, T9o, 65s defend against IP's bet after a check 87 %, 96 %, 86 % of the time without bunching and 47 %, 76 %, 76 % with it).
- **Root action frequencies barely move** in the single-raised pots (OOP leads 43.4 % to 42.7 % on Kh7d2c, 77.4 % to 78.5 % on
  6s5s4d, 64.3 % to 63.5 % on 8d8c3h; IP bets 99+ % after a check either way). The changes are in which hands do it:
  Kh7d2c OOP lead: 64s 50.5 % to 21.1 % of the time, J8s 14.3 % to 1.1 %, Q8s 13.2 % to 1.2 %. In the 3-bet pot IP's
  bet after a check falls from 61.5 % to 47.4 % of the time (AQs 65.7 % to 33.4 %, 87s 58.4 % to 30.3 %) and OOP's lead rises from 93.9 % to 97.5 %.
- **Reading the top-5 tables**: a class "moves" by the total-variation distance of its action mix. A no-bunching solve run on
  by half its iterations drifts by up to 4 to 9 points on the same decisions on Kh7d2c (JSON `noise_floor`, every spot), so moves of about
  10 points or less on mixed hands are inside solver noise (the 3-bet pot's IP decision after a check is noisier: drift up to 10.8 points, mean 6.8 %); larger ones (64s, J8s, Q8s, 96s, AQs, 87s, 76o, T9o) are real.

## Conclusion

Under the rule (below 0.1 % of the pot on every spot means niche), bunching is material on all four spots: 0.6 to 3.7 %
of the pot for the player who ignores it, most on low connected and paired flops. But the effect comes at almost no
cost if solved with `marginal` (1.06 to 1.13x), so the work worth doing is not making `separable` faster: it is
(1) a default for flop roots that is `marginal` when bunching is on (needs the owner's go, since it is a default), and
(2) checking `marginal` on more boards and on turn and river roots, where the docs say `exact` is the accurate one.
Caveats: 4 spots, one pair of ranges per pot type, ranges for the folded seats are the default table (not the
line-specific ranges), 0.3 % accuracy leaves a noise band of about 0.015 to 0.075 bb, and the loss is a best-response bound,
not what a human opponent takes.

## Not done / owed

- The 3-bet pot and 8d8c3h were not repeated with `marginal`. Turn and river roots untested. Nothing run on a GPU (CPU only, no Runpod pods used, $0).
- Table 2's last column and the JSON `both_play_no_bunching_strategy.exploitability_pct_pot` (about 0): with both players
  nodelocked the best-response walk keeps the locks, so that exploitability number is not meaningful; the EV column is.

## Strategy detail per spot (% of the time; top 5 classes by movement)

### 3bp_Kh7d2c (Kh7d2c): strategies

**OOP at the root** (OOP), % of the time, no bunching -> bunching: c 6.1% -> 2.5%, b74.25 93.9% -> 97.5%. Mean class movement 3.64%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| T9s | 3.54% | 11.0 pts | b74.25 78.4%, c 21.6% | b74.25 89.4%, c 10.6% |
| 98s | 3.54% | 8.4 pts | b74.25 84.5%, c 15.5% | b74.25 92.9%, c 7.1% |
| A5s | 3.54% | 8.2 pts | b74.25 86.8%, c 13.2% | b74.25 95.0%, c 5.0% |
| A4s | 3.54% | 7.8 pts | b74.25 89.6%, c 10.4% | b74.25 97.4%, c 2.6% |
| A3s | 3.54% | 7.8 pts | b74.25 89.9%, c 10.1% | b74.25 97.7%, c 2.3% |

**IP after OOP checks** (IP), % of the time, no bunching -> bunching: c 38.5% -> 52.6%, b74.25 61.5% -> 47.4%. Mean class movement 14.49%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| AQs | 3.51% | 32.4 pts | b74.25 65.7%, c 34.3% | b74.25 33.4%, c 66.6% |
| 87s | 2.63% | 28.2 pts | b74.25 58.4%, c 41.6% | b74.25 30.3%, c 69.7% |
| QJs | 3.51% | 19.3 pts | b74.25 72.4%, c 27.6% | b74.25 53.1%, c 46.9% |
| QTs | 3.51% | 19.0 pts | b74.25 68.6%, c 31.4% | b74.25 49.6%, c 50.4% |
| QQ | 5.26% | 17.9 pts | b74.25 53.5%, c 46.5% | b74.25 35.5%, c 64.5% |

**IP facing OOP's b74.25** (IP), % of the time, no bunching -> bunching: f 16.8% -> 18.1%, c 83.2% -> 81.9%. Mean class movement 1.31%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| QTs | 3.51% | 10.5 pts | c 52.6%, f 47.4% | c 42.1%, f 57.9% |
| T9s | 3.51% | 7.1 pts | c 74.0%, f 26.0% | c 66.8%, f 33.2% |
| JTs | 3.51% | 4.2 pts | c 82.4%, f 17.6% | c 78.2%, f 21.8% |
| QJs | 3.51% | 3.6 pts | c 81.4%, f 18.6% | c 77.7%, f 22.3% |
| AJs | 3.51% | 2.5 pts | c 96.0%, f 4.0% | c 93.6%, f 6.4% |

**OOP facing IP's b74.25 after a check** (OOP), % of the time, no bunching -> bunching: f 7.1% -> 8.2%, c 92.5% -> 90.3%, b890 0.3% -> 1.5%. Mean class movement 2.22%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| A4s | 3.54% | 8.3 pts | b890 0.5%, c 74.2%, f 25.4% | b890 4.8%, c 65.8%, f 29.4% |
| A3s | 3.54% | 7.7 pts | b890 0.4%, c 74.2%, f 25.3% | b890 4.5%, c 66.5%, f 29.0% |
| AA | 5.31% | 7.3 pts | b890 1.9%, c 98.1% | b890 9.1%, c 90.9% |
| A5s | 3.54% | 6.3 pts | b890 0.4%, c 74.2%, f 25.4% | b890 3.6%, c 67.9%, f 28.5% |
| T9s | 3.54% | 4.7 pts | b890 0.1%, c 74.2%, f 25.7% | b890 0.2%, c 69.4%, f 30.4% |

### srp_6s5s4d (6s5s4d): strategies

**OOP at the root** (OOP), % of the time, no bunching -> bunching: c 22.6% -> 21.5%, b18.15 77.4% -> 78.5%. Mean class movement 1.25%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| K9s | 0.91% | 13.5 pts | b18.15 46.0%, c 54.0% | b18.15 59.5%, c 40.5% |
| K9o | 2.73% | 7.5 pts | b18.15 54.8%, c 45.2% | b18.15 62.3%, c 37.7% |
| QTo | 2.73% | 2.7 pts | b18.15 40.3%, c 59.7% | b18.15 43.0%, c 57.0% |
| A8s | 0.91% | 2.6 pts | b18.15 86.3%, c 13.7% | b18.15 88.9%, c 11.1% |
| 43s | 0.68% | 2.6 pts | b18.15 87.4%, c 12.6% | b18.15 90.0%, c 10.0% |

**IP after OOP checks** (IP), % of the time, no bunching -> bunching: c 1.3% -> 0.8%, b18.15 98.7% -> 99.2%. Mean class movement 0.48%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| AA | 1.71% | 3.1 pts | b18.15 93.8%, c 6.2% | b18.15 96.8%, c 3.2% |
| KK | 1.71% | 2.1 pts | b18.15 94.7%, c 5.3% | b18.15 96.8%, c 3.2% |
| KTs | 1.14% | 1.6 pts | b18.15 97.1%, c 2.9% | b18.15 98.7%, c 1.3% |
| QJs | 1.14% | 1.4 pts | b18.15 96.7%, c 3.3% | b18.15 98.1%, c 1.9% |
| QQ | 1.71% | 1.2 pts | b18.15 96.7%, c 3.3% | b18.15 97.9%, c 2.1% |

**IP facing OOP's b18.15** (IP), % of the time, no bunching -> bunching: f 1.3% -> 0.2%, c 98.7% -> 99.8%. Mean class movement 1.14%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| JTs | 1.14% | 14.4 pts | c 83.9%, f 16.1% | c 98.3%, f 1.7% |
| QTs | 1.14% | 13.8 pts | c 85.2%, f 14.8% | c 98.9%, f 1.1% |
| JTo | 3.43% | 12.0 pts | c 86.5%, f 13.5% | c 98.5%, f 1.5% |
| QTo | 3.43% | 9.0 pts | c 90.0%, f 10.0% | c 99.0%, f 1.0% |
| QJs | 1.14% | 1.4 pts | c 98.1%, f 1.9% | c 99.5%, f 0.5% |

**OOP facing IP's b18.15 after a check** (OOP), % of the time, no bunching -> bunching: f 13.2% -> 12.9%, c 86.8% -> 87.0%, b975 0.0% -> 0.1%. Mean class movement 0.39%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| QTo | 2.73% | 4.4 pts | c 36.0%, f 64.0% | c 40.4%, f 59.6% |
| K9o | 2.73% | 4.3 pts | c 51.3%, f 48.7% | c 55.5%, f 44.5% |
| K9s | 0.91% | 3.0 pts | c 50.8%, f 49.2% | c 53.8%, f 46.2% |
| T9o | 2.73% | 1.0 pts | c 48.3%, f 51.7% | c 47.4%, f 52.6% |
| JTo | 2.73% | 0.9 pts | c 1.0%, f 99.0% | c 2.0%, f 98.0% |

### srp_8d8c3h (8d8c3h): strategies

**OOP at the root** (OOP), % of the time, no bunching -> bunching: c 35.7% -> 36.5%, b18.15 64.3% -> 63.5%. Mean class movement 2.08%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| 76o | 2.95% | 16.3 pts | b18.15 79.3%, c 20.7% | b18.15 63.0%, c 37.0% |
| A7s | 0.98% | 12.9 pts | b18.15 71.0%, c 29.0% | b18.15 83.8%, c 16.2% |
| 65s | 0.98% | 10.5 pts | b18.15 73.3%, c 26.7% | b18.15 62.8%, c 37.2% |
| 54s | 0.98% | 6.8 pts | b18.15 70.9%, c 29.1% | b18.15 64.2%, c 35.8% |
| J9o | 2.95% | 6.0 pts | b18.15 10.6%, c 89.4% | b18.15 4.6%, c 95.4% |

**IP after OOP checks** (IP), % of the time, no bunching -> bunching: c 0.4% -> 0.2%, b18.15 99.6% -> 99.8%. Mean class movement 0.12%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| AA | 1.77% | 0.5 pts | b18.15 98.5%, c 1.5% | b18.15 99.0%, c 1.0% |
| KQs | 1.18% | 0.3 pts | b18.15 99.3%, c 0.7% | b18.15 99.6%, c 0.4% |
| AKs | 1.18% | 0.3 pts | b18.15 99.3%, c 0.7% | b18.15 99.6%, c 0.4% |
| K9s | 1.18% | 0.3 pts | b18.15 99.3%, c 0.7% | b18.15 99.6%, c 0.4% |
| KQo | 3.54% | 0.3 pts | b18.15 99.4%, c 0.6% | b18.15 99.6%, c 0.4% |

**IP facing OOP's b18.15** (IP), % of the time, no bunching -> bunching: f 0.6% -> 0.6%, c 99.4% -> 99.4%. Mean class movement 0.13%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| 75s | 1.18% | 5.6 pts | c 99.9%, f 0.1% | c 94.3%, f 5.7% |
| A2s | 1.18% | 1.4 pts | c 97.2%, f 2.8% | c 98.6%, f 1.4% |
| K6s | 1.18% | 0.8 pts | c 86.0%, f 14.0% | c 85.3%, f 14.7% |
| KTo | 3.54% | 0.7 pts | c 99.0%, f 1.0% | c 99.7%, f 0.3% |
| KJo | 3.54% | 0.1 pts | c 99.7%, f 0.3% | c 99.8%, f 0.2% |

**OOP facing IP's b18.15 after a check** (OOP), % of the time, no bunching -> bunching: f 23.6% -> 25.8%, c 76.4% -> 74.2%. Mean class movement 2.37%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| 76o | 2.95% | 39.4 pts | c 86.6%, f 13.4% | c 47.3%, f 52.7% |
| T9o | 2.95% | 19.5 pts | c 95.5%, f 4.5% | c 76.0%, f 24.0% |
| 65s | 0.98% | 10.2 pts | c 86.3%, f 13.7% | c 76.2%, f 23.8% |
| QJo | 2.95% | 8.1 pts | c 64.6%, f 35.4% | c 56.5%, f 43.5% |
| T9s | 0.98% | 4.6 pts | c 98.0%, f 2.0% | c 93.4%, f 6.6% |

### srp_Kh7d2c (Kh7d2c): strategies

**OOP at the root** (OOP), % of the time, no bunching -> bunching: c 56.6% -> 57.3%, b18.15 43.4% -> 42.7%. Mean class movement 1.31%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| 64s | 0.93% | 29.4 pts | b18.15 50.5%, c 49.5% | b18.15 21.1%, c 78.9% |
| J8s | 0.93% | 13.2 pts | b18.15 14.3%, c 85.7% | b18.15 1.1%, c 98.9% |
| Q8s | 0.93% | 12.1 pts | b18.15 13.2%, c 86.8% | b18.15 1.2%, c 98.8% |
| 53s | 0.93% | 10.0 pts | b18.15 47.8%, c 52.2% | b18.15 37.8%, c 62.2% |
| 96s | 0.93% | 6.8 pts | b18.15 64.9%, c 35.1% | b18.15 58.0%, c 42.0% |

**IP after OOP checks** (IP), % of the time, no bunching -> bunching: c 0.1% -> 0.1%, b18.15 99.9% -> 99.9%. Mean class movement 0.02%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| A8s | 1.2% | 0.1 pts | b18.15 99.7%, c 0.3% | b18.15 99.8%, c 0.2% |
| AKs | 0.9% | 0.1 pts | b18.15 99.2%, c 0.8% | b18.15 99.3%, c 0.7% |
| K5s | 0.9% | 0.1 pts | b18.15 99.8%, c 0.2% | b18.15 99.7%, c 0.3% |
| AKo | 2.7% | 0.1 pts | b18.15 99.6%, c 0.4% | b18.15 99.7%, c 0.3% |
| KK | 0.9% | 0.1 pts | b18.15 99.8%, c 0.2% | b18.15 99.7%, c 0.3% |

**IP facing OOP's b18.15** (IP), % of the time, no bunching -> bunching: f 3.3% -> 3.1%, c 96.7% -> 96.9%. Mean class movement 0.6%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| A8o | 3.6% | 8.9 pts | c 65.3%, f 34.7% | c 74.2%, f 25.8% |
| 65s | 1.2% | 7.3 pts | c 91.7%, f 8.3% | c 84.4%, f 15.6% |
| 54s | 1.2% | 4.0 pts | c 91.2%, f 8.8% | c 87.2%, f 12.8% |
| A4s | 1.2% | 3.0 pts | c 80.0%, f 20.0% | c 82.9%, f 17.1% |
| A5s | 1.2% | 2.5 pts | c 83.0%, f 17.0% | c 85.5%, f 14.5% |

**OOP facing IP's b18.15 after a check** (OOP), % of the time, no bunching -> bunching: f 53.0% -> 53.9%, c 47.0% -> 46.1%. Mean class movement 0.98%.

| class | share of range | moved | no bunching | bunching |
|---|---|---|---|---|
| 96s | 0.93% | 28.7 pts | c 70.0%, f 30.0% | c 41.4%, f 58.6% |
| 64s | 0.93% | 26.1 pts | c 31.1%, f 68.9% | c 5.1%, f 94.9% |
| Q9s | 0.93% | 13.6 pts | c 60.8%, f 39.2% | c 47.2%, f 52.8% |
| 53s | 0.93% | 9.8 pts | c 24.4%, f 75.6% | c 14.7%, f 85.3% |
| Q8s | 0.93% | 2.8 pts | c 2.9%, f 97.1% | c 0.1%, f 99.9% |

