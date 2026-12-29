# Three-way all-ins count the folded players' cards, 2026-12-29

Branch `theta-3way-folds-1229` (from 43b5b186). Follows `results/bunching_3way_2026-12-22/`, where every derived model missed an independent Monte
Carlo by up to 0.004 equity and three-way showdowns of the enumerated preflop engine kept the plain table. That was a wrong answer where many
players fold before a cheap call: on a satellite table (8 left, 4 seats) the big blind called an all-in and a call with 56.0 % of hands, GTO Wizard with 44.9 %.

## The way

The shift is measured, not derived (`crates/theta-preflop/src/bunching/three_way.rs`). For one player of the showdown:

- **Deals:** the two others' hands from their ranges in the solve (evenly spread numbers, no seed), one of 4,096 fixed boards whose 1,326 hands are ranked
  once, and one hand of each of the 169 classes at the same time.
- **Weight** of a deal: `prod_j P(folder j folds | the 11 cards seen are dead) / P(j folds)`, exact for each folder by inclusion and exclusion. No folder is dealt.
- **Two folders never hold the same card.** The product does not know that; it missed about a twentieth of the shift behind five folders who play many hands. A card is dead
  in none of their hands with probability `1 - sum q_j`, not `prod (1 - q_j)`: each card seen brings the ratio of the two, `q_j` from ranges weighed by what the others
  leave. (Weighing the ranges alone, without that factor, made it worse: 0.85 of the shift.)
- **Only the difference is used:** the shares of the 13 orders of finish with the weight less those without, from the same deals, are added to the plain table's. Noise is
  that of the weights' spread; deals are added until it is small (about 1,000 behind tight folders, 40,000 behind wide ones).
- **Orders of finish, not equity:** side pots, ICM, bounties and FGS are paid as before.

In the solver (`nash/three_way.rs`) the plain tables, their updates (CPU and GPU) and the weights stay as they were; the shift is added in the two places
that read a showdown, so EVs, totals, best responses and exploitability are of one game. It is measured again when a range moved by 5 % of itself, but not before
the solve has half as many iterations again; coarser before iteration 60. A side is left plain where the two others together hold fewer than one deal in 100,000.

## Against a Monte Carlo that deals the folders

`examples/bunching_three_way.rs`, 3M deals a number (standard error 0.0002 to 0.0003). Chip EV, no rake, blinds 0.5/1bb, ante a player from the stack; ranges
from the solve (300 iterations). All three seats looked at, ten classes each (AA TT AKo 76s 22 65o K5o KTs A5s Q8o). Error of the share of the pot:

| Spot | In (%) | Folds before | Plain: mean / max | Now: mean / max |
|---|---|---|---|---|
| 8 players 20bb, CO jams, BTN and BB call | 22.9, 9.6, 6.2 | 5 | 0.0031 / 0.0086 | 0.0005 / 0.0014 |
| 4 players 5bb, CO jams, BTN and BB call | 39.1, 24.4, 46.6 | 1 | 0.0018 / 0.0036 | 0.0004 / 0.0010 |
| 4 players 10bb, CO jams, SB and BB call | 25.6, 13.4, 8.9 | 1 | 0.0007 / 0.0017 | 0.0003 / 0.0007 |
| 5 players 8bb, BTN jams, SB and BB call | 40.8, 28.8, 25.9 | 2 | 0.0047 / 0.0104 | 0.0004 / 0.0013 |
| 6 players 15bb, LJ jams, CO and BB call | 16.3, 7.7, 4.7 | 3 | 0.0010 / 0.0027 | 0.0004 / 0.0010 |
| 7 players 12bb, HJ jams, BTN and SB call | 24.4, 12.4, 8.3 | 4 | 0.0028 / 0.0068 | 0.0005 / 0.0018 |
| 8 players 30bb, UTG jams, HJ and BB call | 6.5, 3.0, 1.4 | 5 | 0.0006 / 0.0017 | 0.0002 / 0.0005 |
| 8 players 10bb, BTN jams, SB and BB call | 39.1, 26.8, 20.5 | 5 | 0.0090 / 0.0178 | 0.0007 / 0.0017 |
| 8 players, HJ 3.7bb jams, BTN 1.6bb and BB 7.4bb call | 45.1, 66.2, 81.9 | 5 | 0.0131 / 0.0299 | 0.0008 / 0.0019 |
| **all** | | | **0.0041 / 0.0299** | **0.0005 / 0.0019** |

Raw: `against_the_monte_carlo.jsonl`, `.txt`. The spot of 22 December: TT, AKo, 76s, 22 of the big blind are a test (within 0.0015).

Theta's Monte Carlo engine, which deals every seat, on a push/fold table of five: behind an all-in and a call the gap is 0.36 points now, 0.72 before; the largest
(BB behind CO's jam and BTN's call) 19.3 % for its 19.5 %, before 22.2 % (`monte_carlo_engine.txt`).

## The satellite

8 left, 4 seats, stacks 45.5 / 10 / 12.5 / 3.67 / 9.27 / 1.63 / 12.55 / 7.4bb, ante 0.125bb a player, plain ICM, push or fold. BB after HJ's all-in and BTN's call:

| | Before | Now | From scratch (`check_3way.js`, each with its own ranges) | GTO Wizard |
|---|---:|---:|---:|---:|
| calls | 56.0 % | 45.7 % | | 44.9 % |
| 65o, call less fold | +$0.10 | -$1.61 | -$1.64 (± 0.07) | -$2.02 |
| 76o | | -$0.87 | -$0.82 (± 0.07) | -$1.19 |
| K5o | | -$0.25 | -$0.31 (± 0.07) | -$0.69 |
| KK | | $41.93 | $42.01 (± 0.07) | $41.24 |

Next to GTO Wizard's 91 common spots, mean gap in points (largest): first in or one all-in 0.56 (3.4) before, 0.45 (2.4) now; behind two or more 0.65 (11.1) before, 0.33 (4.4) now.
SB's re-jam behind the same two stays apart: 22.9 % for its 18.5 % (23.4 % before). Not looked into; GTO Wizard lets a fourth player in, this engine does not.

## Time

Release build, 4 cores, seconds, whole program (two runs each, one for the raise tree):

| | Before | Now | |
|---|---:|---:|---:|
| Satellite push/fold, ICM | 17.3 | 21.2 | x1.23 |
| Satellite push/fold, FGS 2 | 28.0 | 31.7 | x1.13 |
| 9 players 20bb, push/fold, 300 iterations | 18.3 | 22.5 | x1.23 |
| 6 players 20bb, raise tree, 300 iterations | 109.1 | 105.6 | x0.97 |

Raise tree: 6 players, 20bb, opens to 2.2bb (SB 3bb), Theta's other default sizes, 416 decisions and ends listed.

## Unchanged, to the bit

`bunching: "none"`, HRC mode, tables of two and three (nobody folds before a three-way showdown): answers of the program before and after compared. Two-way ends' tables are the same code.
A `.theta` file from before is refused as one of an earlier Theta (it lacks more than these numbers): solve the hand again.

Goldens recorded again: `nash_pushfold_bunching` (its step with the folders counted; EVs by up to 0.0002bb) and `nash_fgs_depth1` (EVs by 1e-7 of themselves).

## Left

- FGS values its next hands by a simulation of its own that removes the live hands only.
- Two-way showdowns do not have the factor for two folders sharing a card.
- The noise that stays is about 0.0005 of the pot a class, the same for the same ranges on every machine.

## Read again by somebody else

A second Monte Carlo, written apart (its own hand ranking, side pots, prizes and a bounty; every seat dealt; 3M deals), over six other tables (5 to 9 players, 3 to 15 bb): mean and largest error of a class at the showdown
fell from 0.29 / 0.56 bb to 0.013 / 0.029 bb at 9 players with 6 bb, and alike elsewhere. The largest it met is 0.0029 of the pot (9 players, 3 bb, very wide folders), above the 0.0019 of the nine spots here.

**The SB who re-jams behind a jam and a call** (22.9 % here, 18.5 % in GTO Wizard) differs because this engine lets three players into a pot: the BB cannot come in as the fourth. The Monte Carlo engine gives 23.2 % with three per pot and 18.2 % with four.
