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
| `four.mjs` | a wide four-player river, both timed |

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
