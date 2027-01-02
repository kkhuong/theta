# Badugi: draw 2 solved on graphics cards, and lessons for a net (2027-01-01)

Limit badugi 10/20 (blinds 5/10, no ante), four bets a round, deep stacks, chips only (no ICM). Solver: `theta-draw`
`solve/table/card.rs` (CubeCL 0.11.4, CUDA), hand buckets, every line with its own strategy. Commands: `scripts/badugi/runpod.py
lessons`, which runs `draw_two_lessons FILE PLAYERS none 0 THREADS 77 check`, then `... OUT HOURS THREADS SEED card`.

## Is the card right? (128 made-up spots of each table, % of the pot)

| Table, card | One half pass apart from the processor, at most | A perfect opponent wins after 200 passes, mean and worst | Wrong about its own strategy, at most |
|---|---|---|---|
| 3-max, L40S | 0.00101 | 0.057, 0.146 | 0.00035 |
| 6-max, L40S | 0.00065 | 0.057, 0.165 | 0.00049 |
| 3-max, RTX 4090 | 0.00101 | 0.057, 0.146 | 0.00035 |

What a perfect opponent wins is counted by the processor's solver, from the card's strategy.

## How sure is a lesson? (two spots, three solves with the ranges changed by a millionth, % of the pot)

| Passes | Apart, hands held | Apart, worst bucket | A perfect opponent wins |
|---|---|---|---|
| 50 | 0.08 to 0.36 | 2.2 | 1.1 to 1.3 |
| 100 | 0.04 to 0.29 | 1.7 | 0.38 to 0.45 |
| 200 | 0.02 to 0.11 | 0.70 | 0.12 to 0.14 |
| 400 | 0.01 to 0.05 | 0.53 | 0.04 to 0.06 |
| 800 | 0.00 to 0.03 | 0.20 | 0.02 |

## Speed (128 spots side by side, 200 passes, secure cloud prices)

| Card | Lessons an hour | $ an hour | $ per 10,000 |
|---|---|---|---|
| L40S | 16,900 | 1.09 | 0.64 |
| RTX 4090 | 18,500 | 0.89 | 0.48 |
| RTX 5090 | 25,700 | 1.39 | 0.54 |

## Lessons made (Hugging Face `kkhuong/theta-badugi`)

| Folder | Tables | Lessons | From solved, mean and worst |
|---|---|---|---|
| `lessons/draw2-first-card` | 3-max, 6-max, seed 1 | 5,120 | 0.055%, 0.220% (6-max part) |
| `lessons/draw2-50k` | 3-max and 4-max (RTX 4090), 5-max and 6-max (RTX 5090), seed 1 | 77,952 | 0.054%, 0.270% (6-max part) |

Each lesson keeps its own distance from solved (the second number of its record).

## What a net learns from them (RTX 4090, 8 minutes each; gap in % of the pot on 3,000 spots kept apart)

| Net | Lessons | Hands held | All buckets |
|---|---|---|---|
| numbers of its own for every bucket, 12 minutes | 4,642 | 1.17 | 1.65 |
| one small net for every bucket, 128 wide | 4,642 | 0.71 | 1.02 |
| the same | 9,000 | 0.54 | 0.82 |
| the same | 18,000 | 0.46 | 0.72 |
| the same | 35,287 | 0.41 | 0.64 |
| 192 wide, 5 steps | 35,287 | 0.45 | 0.70 |
| 64 wide | 35,287 | 0.41 | 0.63 |

The first two rows were measured on 478 spots of 3-max and 6-max, the others on 3-max and 5-max.

## Draw 1 solved with the net of 77,952 lessons (`nets/draw2-78k`, RTX 4090, 45 minutes, 64 wide)

What a perfect opponent wins by leaving the strategy in draw 1, % of the pot: all 144 spots after it solved without the net (`grade_draw_one`, 200 passes each, seed 1; odd rows are usual lines, even ones rare). "Each pass" asked the net about the play of every single pass, "average" about the average play so far, which is what the program does now.

| Table | Pot | 1 in | Trained | Each pass | Average | Average, as the net sees it | Net's mean error there |
|---|---|---|---|---|---|---|---|
| 3-max | 45 | 24 | 0.38 | 1.48 | 0.30 | 0.30 | 0.29 |
| 3-max | 40 | 47 | 2.19 | 2.25 | 2.03 | 0.51 | 0.49 |
| 3-max | 40 | 86 | 0.49 | 2.17 | 2.42 | 0.98 | 0.85 |
| 3-max | 50 | 425 | 2.36 | 1.79 | 1.11 | 0.55 | 0.49 |
| 3-max | 70 | 86 | 0.62 | 0.93 | 0.59 | 0.33 | 0.57 |
| 3-max | 40 | 51 | 0.95 | 1.27 | 0.19 | 0.09 | 0.23 |
| 3-max | 45 | 18 | 0.52 | 1.67 | 0.40 | 0.20 | 0.29 |
| 3-max | 45 | 18 | 0.52 | 1.67 | 0.40 | 0.20 | 0.29 |
| 3-max | 40 | 86 | 0.49 | 2.17 | 2.42 | 0.98 | 0.85 |
| 3-max | 20 | 73 | 0.64 | 3.20 | 1.94 | 0.25 | 0.54 |
| 3-max | 45 | 24 | 0.38 | 1.48 | 0.30 | 0.30 | 0.29 |
| 3-max | 70 | 145 | 1.05 | 0.85 | 1.51 | 1.05 | 0.26 |
| 6-max | 65 | 372 | 1.37 | 0.71 | 1.13 | 1.01 | 0.40 |
| 6-max | 50 | 12085 | 12.06 | 1.34 | 3.28 | 3.03 | 1.02 |
| 6-max | 55 | 194 | 2.28 | 1.80 | 0.60 | 0.90 | 0.41 |
| 6-max | 90 | 2255 | 1.33 | 1.09 | 0.92 | 0.26 | 0.82 |
| 6-max | 70 | 804 | 0.95 | 0.97 | 0.36 | 0.11 | 0.61 |
| 6-max | 25 | 1048 | 2.24 | 2.57 | 14.37 | 3.27 | 2.07 |
| 6-max | 40 | 45 | 0.25 | 1.54 | 0.78 | 0.42 | 0.39 |
| 6-max | 45 | 116 | 0.80 | 1.39 | 0.77 | 0.60 | 0.72 |
| 6-max | 45 | 65 | 0.69 | 1.39 | not run | | |
| 6-max | 55 | 5280 | 4.83 | 1.15 | not run | | |
| 6-max | 45 | 45 | 0.76 | 1.71 | not run | | |
| 6-max | 50 | 12621 | 15.99 | 1.35 | not run | | |
| 3-max, usual, mean | | | 0.48 | 1.65 | 1.07 | 0.52 | 0.52 |
| 3-max, rare, mean | | | 1.28 | 1.84 | 1.20 | 0.44 | 0.38 |

Three of the six usual 3-max lines came up twice. The net is not good enough yet: better than the trained table on rare lines only. Where it fails it is most wrong about the spots it is asked, so the next lessons (`lessons/draw2-asked`) are of those.

## Draw 1 solved with the net of 105,000 lessons (`nets/draw2-105k`, RTX 4090, 64 wide)

It learned from the lessons above and those of the spots it is asked itself (`lessons/draw2-asked`), half of every batch, the second half of the time in full precision. On spots it never saw it is off by 0.288% of the pot for hands held (78k net: 0.320%), 0.451% for all buckets. Graded as above (`grade_draw_one`, 200 passes each, seed 1), no line twice:

| Table | Pot | 1 in | Trained | With the net | As the net sees it | Net's mean error there |
|---|---|---|---|---|---|---|
| 3-max | 45 | 24 | 0.38 | 1.16 | 0.29 | 0.22 |
| 3-max | 40 | 47 | 2.19 | 1.26 | 0.16 | 0.36 |
| 3-max | 40 | 86 | 0.49 | 1.51 | 0.27 | 0.48 |
| 3-max | 50 | 425 | 2.36 | 0.98 | 0.39 | 0.44 |
| 3-max | 70 | 86 | 0.62 | 0.35 | 0.25 | 0.34 |
| 3-max | 40 | 51 | 0.95 | 0.32 | 0.05 | 0.19 |
| 3-max | 45 | 18 | 0.52 | 0.88 | 0.21 | 0.23 |
| 3-max | 50 | 186 | 1.60 | 1.98 | 0.19 | 0.45 |
| 3-max | 60 | 83 | 0.60 | 1.03 | 0.64 | 0.41 |
| 3-max | 40 | 13 | 0.37 | 0.54 | 0.46 | 0.18 |
| 3-max | 40 | 382 | 1.47 | 1.23 | 0.56 | 0.56 |
| 3-max | 45 | 102 | 1.36 | 1.13 | 0.14 | 0.20 |
| 6-max | 65 | 372 | 1.37 | 1.23 | 0.58 | 0.29 |
| 6-max | 50 | 12085 | 12.06 | 2.90 | 2.53 | 1.38 |
| 6-max | 55 | 194 | 2.28 | 1.18 | 0.52 | 0.43 |
| 6-max | 90 | 2255 | 1.33 | 1.17 | 0.22 | 0.48 |
| 6-max | 70 | 804 | 0.95 | 0.79 | 0.14 | 0.40 |
| 6-max | 25 | 1048 | 2.24 | 5.38 | 2.05 | 1.22 |
| 6-max | 40 | 45 | 0.25 | 0.13 | 0.06 | 0.23 |
| 6-max | 45 | 116 | 0.80 | 0.62 | 0.73 | 0.36 |
| 6-max | 45 | 65 | 0.69 | 2.81 | 0.70 | 0.45 |
| 6-max | 55 | 5280 | 4.83 | 1.55 | 1.48 | 0.31 |
| 6-max | 45 | 45 | 0.76 | 0.98 | 0.33 | 0.25 |
| 6-max | 50 | 12621 | 15.99 | 1.09 | 0.26 | 0.58 |

| Mean | Lines | Trained | With the net |
|---|---|---|---|
| 3-max, usual | 6, the net better on 2 | 0.68 | 1.03 |
| 3-max, rare | 6, the net better on 4 | 1.47 | 1.03 |
| 6-max, usual | 6, the net better on 4 | 1.05 | 1.19 |
| 6-max, rare | 6, the net better on 5 | 6.21 | 2.12 |
| 1 in 100 or more often | 11, the net better on 4 | 0.71 | 1.00 |
| rarer than 1 in 100 | 13, the net better on 11 | 3.74 | 1.63 |

So Study solves draw 1 with the net only where a line comes up less than 1 in 100 times, and keeps the trained answer elsewhere. The bound was chosen on these 24 lines, and no others were held back to check it. One line is much worse with the net (6-max, pot 25: 5.38 in place of 2.24); there the net itself still saw a loss of 2.05.
