# Badugi tables with short stacks, and how much early passes should count (2027-01-02)

Limit badugi, blinds 5/10, bets 10/20, no ante, four bets a round, three draws, equal stacks. Trained with `train_table` (theta-draw) on rented
machines of 16 cores (Runpod cpu5c and cpu3c) and a Mac; graded with `grade_spots` and `grade_table` (theta-draw examples).

**How they are graded:** lines are dealt at random as the strategy itself plays. In each where two players are left, both get a perfect
opponent for the round named (the rest of the hand is played by the strategy). "Off by" is what the two win from that together, halved, in % of the pot.
It measures two-player spots only, and only that round.

## Averaging by `t`, `t^2` or `t^4`

The regrets are the same in all three; only the average strategy differs. Same lines for each row.

| Table | Passes | Round | `t` | `t^2` | `t^4` |
|---|---|---|---|---|---|
| 3-max, 10bb | 50,000 | draw 1 | 2.88 | 3.10 | 3.78 |
| | | draw 2 | 3.81 | 4.46 | 5.93 |
| | | draw 3 | 3.70 | 4.01 | 4.49 |
| 3-max, 6bb | 2,365,160 (`t`), 4,117,840 (`t^4` after that) | draw 1 | 1.09 | | 1.40 |
| | | draw 2 | 1.20 | | 1.44 |
| | | draw 3 | 2.01 | | 2.12 |

A perfect opponent for the whole rest of the hand (3-max, 10bb, 50,000 passes), also for mixes, named by the powers used before draw 1, then on draws 1, 2 and 3:

| From | `t` everywhere | 4-4-1-1 | 4-4-2-1 | 4-4-4-1 | `t^4` everywhere |
|---|---|---|---|---|---|
| draw 1 to the end | 17.40 | 18.91 | 19.57 | 20.52 | 21.34 |
| draw 2 to the end | 6.33 | 6.87 | 7.39 | 8.18 | 8.94 |

At the table the order turns round: at 2-max with 12bb after 20,000 passes `t^4` wins 0.36 chips a hand from `t`, `t^2` wins 0.18. A strategy that
beats another is not the one that is harder to beat. What counts for study is the second, so passes count `t`. For some hours this night
the trainings ran by `t^4`; the trainer takes those up and goes on by `t`. The name of each version kept in the dataset says which it was
(`history/TABLE/PASSES-t1`, `-t4`, `-t4-then-t1`).

## Tables so far

| Table | Passes | draw 1 | draw 3 |
|---|---|---|---|
| 3-max, 10bb | 1,121,980 | 1.38 | 3.19 |
| 3-max, 15bb | 775,520 | 3.62 | 4.24 |
| 3-max, 20bb | 712,620 | 3.41 | 3.77 |

These three were averaged by `t^4`. Draw 3 levels off at 2 to 4 % however long a table is trained: hands that share a bucket play alike. The app
solves that round anew for the line on screen, which takes the error away.

## Machines

An EPYC 9575F did 4 passes a second where others do 100 to 200, twice; why is not known. `runpod.py` gives such a machine back.
