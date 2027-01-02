# Theta, GTOpen and a count of our own, 2027-01-01

What the numbers of `docs/design/gtopen_solver_2027-01.md` come from. GTOpen 1.133.1 (`9d951ccdb`, its own release build, CPU), Theta at the head of
`theta-gtopen-solver-0101` (`fast-test` build, CPU, no tuning, no cache), one machine with 4 cores. Chips in big blinds unless said; every ante is named in the spot.

| File | What it does |
|---|---|
| `rules.mjs` | the third count: posting, who acts, who may raise and how much, side pots, rake, ICM by every finishing order (and by an integral for big fields), bounties. Shares nothing with either program |
| `small.mjs`, `rand.mjs`, `ends.mjs` | every end of Theta's push-or-fold and raise trees against it: 20 chosen hands, then random ones (`node rand.mjs SEED SECONDS`) |
| `rivers.mjs`, `river.mjs` | 15 rivers of 2 to 4 players: Theta's strategy in a tree of our own, each player's EV and best response counted over every deal |
| `rivers_gtopen.mjs`, `both.mjs` | the same with GTOpen's strategy |
| `pre.mjs`, `judge_pre.mjs`, `deal.mjs` | push or fold in both; then each program's strategy played with real cards, and the EVs it claims held against the ones it gets |
| `four.mjs` | four players on rivers and turns, both timed (Theta: `cargo build --release`) |
| `four_count.mjs` | the count of a four-player showdown without every deal, held against every deal |

## Four players, timed

| Spot (30 in the pot, 60 / 15 / 35 / 20 behind, bet 50 % or all-in, raise all-in) | Hands | Iterations | GTOpen | Theta | Theta takes | Left to gain at the end, mean of the four, GTOpen / Theta |
|---|---|---|---|---|---|---|
| River, wide | 124 to 175 | 50 | 0.21 s | 7.8 s | 37 times | 0.47 / 0.34 % of the pot |
| River, middle | 27 to 44 | 100 | 0.066 s | 0.57 s | 8 times | 0.09 / 0.13 % |
| River, thin | 6 to 10 | 200 | 0.054 s | 0.15 s | 3 times | 0.01 / 0.01 % |
| Turn, middle | 30 to 44 | 20 | 0.79 s | 10.7 s | 14 times | 1.7 / 1.6 % |
| Turn, thin | 6 to 10 | 50 | 0.25 s | 1.4 s | 6 times | 0.18 / 0.22 % |
| River, middle, prizes 50 / 30 / 20 / 10 | 27 to 44 | 20 | 0.060 s | 6.8 s | 110 times | other units |

Both on the processor, one check of the accuracy at the end, no ante beyond the pot, no rake, board Qh9c5d2s(7h). The ranges are in `four.mjs`.

## Again

`THETA=path/to/theta`, a GTOpen server on port 3791 (`GTP` names another), Node 22, no packages.

## Dealt with real cards

Most any seat's claimed EV is off from what the same strategy wins, in bb (24 to 55 million deals each; one standard error beside it). No rake.

| Spot | GTOpen | Theta | Standard error |
|---|---|---|---|
| 3 players, 5 / 12 / 20 bb, 1 bb ante of the big blind, chips | 0.0083 | 0.0012 | 0.0013 |
| the same, prizes 50/30/20 | 0.0014 | 0.0001 | 0.0002 |
| 3 players, 7 / 15 / 11 bb, no ante, progressive bounties 10 / 25 / 5, prizes 50/30/20 | 0.0021 | 0.0003 | 0.0004 |
| 8 players with 10 bb each, 1 bb ante of the big blind, 8 prizes | 0.0038 | 0.0014 | 0.0002 |
| 8 players, 22 / 9 / 14 / 31 / 6 / 12 / 18 / 10 bb, 1 bb ante of the big blind, 8 prizes | 0.0050 | 0.0009 | 0.0003 |
| 6 players here and 12 elsewhere, 15 paid, 1 bb ante of the big blind | 0.0040 | 0.0010 | 0.0005 |
| 6 players here and 4 elsewhere, progressive bounties, 8 paid, 1 bb ante of the big blind | 0.0097 | 0.0008 | 0.0006 |

GTOpen's big blind ante is paid on top of the stacks above, so Theta's big blind was given 1 bb more.
