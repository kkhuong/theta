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
