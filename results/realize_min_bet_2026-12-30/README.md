# The smallest bet in the flops a preflop solve values by itself (2026-12-30)

`nash` with `postflop: realization` solves its sample flops with a smallest bet of one big blind now, as every spot after the flop. Here: no smallest bet (before)
against it, `node measure.mjs THETA JOBS [ROW...]`. Monte Carlo, 3 million deals, one thread, one round, one flop per end, flop 33 %, turn 75 %, else all-in, default accuracy;
small blind 0.5bb, the big blind posts the ante (bb in the table, blind first). Both sides share the seed. Decisions reached in more than 1 % of the hands. EV of who acts,
averaged over the range; under ICM (50/30/20) prize money over what a big blind is worth (all prizes over all chips). Noise: none against none with another seed.

| hand | ante | ends solved | decisions | frequency, points: largest / mean | EV, bb: largest / mean | processor seconds before / after | the largest |
|---|---|---|---|---|---|---|---|
| 15bb, blind against blind, chips | 0 | 2 | 4 | 4.34 / 1.03 | 0.1213 / 0.0533 | 412 / 405 | [] C0.5 43.4 → 39.1 % |
| 30bb, blind against blind, chips | 1 | 2 | 6 | 0.86 / 0.19 | 0.0847 / 0.0322 | 399 / 403 | [R3.5] C2.5 30.3 → 29.4 % |
| 100bb, blind against blind, chips | 0 | 2 | 5 | 2.21 / 0.82 | 0.1293 / 0.0575 | 497 / 449 | [] R3.5 50.5 → 48.3 % |
| 15bb, three players, ICM | 0 | 2 | 13 | 3.79 / 0.74 | 0.0651 / 0.0176 | 436 / 435 | [C1, C0.5] R5.5 12.9 → 16.7 % |
| 30bb, three players, ICM | 0.5 | 2 | 18 | 3.91 / 0.82 | 0.0492 / 0.0128 | 435 / 470 | [C1, R4.5] F 83.8 → 79.9 % |
| 30bb, three players, chips, no limp (control) | 1 | 2 | 10 | 0.00 / 0.00 | 0.0000 / 0.0000 | 420 / 401 |  |
| noise: 15bb, blind against blind, chips | 0 | 2 | 4 | 1.13 / 0.38 | 0.0394 / 0.0153 | 412 / 401 | [] C0.5 43.4 → 42.3 % |
| 60bb, three players, chips | 0.5 | 4 | 14 | 2.29 / 0.48 | 0.1966 / 0.0447 | 1009 / 1006 | [F] C0.5 45.5 → 43.2 % |
| 60bb, three players, ICM | 0 | 4 | 11 | 4.45 / 0.72 | 0.0100 / 0.0048 | 997 / 998 | [F] C0.5 47.0 → 42.5 % |
| noise: 30bb, blind against blind, chips | 1 | 2 | 6 | 1.74 / 0.63 | 0.6780 / 0.2988 | 415 / 406 | [R3.5] F 58.8 → 60.5 % |
| noise: 100bb, blind against blind, chips | 0 | 2 | 5 | 4.65 / 1.73 | 0.6470 / 0.1910 | 500 / 506 | [] C0.5 22.6 → 27.3 % |
| noise: 15bb, three players, ICM | 0 | 2 | 14 | 5.33 / 0.92 | 0.0593 / 0.0177 | 498 / 490 | [F, R3.5] C2.5 13.0 → 18.4 % |
| noise: 30bb, three players, ICM | 0.5 | 2 | 16 | 7.10 / 1.31 | 0.1208 / 0.0239 | 489 / 495 | [C1] F 54.9 → 62.0 % |

- Without a limped pot nothing moves, to the bit: from about 3bb on 33 % is a big blind anyway.
- With one, frequencies move by up to 4.5 points (mean 0.2 to 1.0) and EVs by up to 0.20bb (mean 0.005 to 0.06). In the four hands of the last rows another seed moves
  the frequencies more than the rule does, the largest and the mean: with one flop an end and one round the rule's effect there is not told from the noise of
  the deals. In the 15bb chip hand the rule moves more than the seed (4.3 points against 1.1). The two 60bb hands have no noise row.
- With an ante of 1bb the limped pot is 3bb and the bet goes from 0.99 to 1: practically the same game.
- Time: the same.
- 60bb: four ends are solved, since the limped pot is the third or fourth most frequent; with two, nothing moved.
- Not measured: several flops and rounds, 100bb under ICM, more than three players.
