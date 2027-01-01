# Three players: ends of a hand counted by the weights of pairs (2027-01-01)

The method: `docs/reference/multiway.md`, "Three players, many hands" (`showdown/three_way.rs`). Intel Xeon at 2.1 GHz, 4 cores, every build for that processor, nothing else
running; the machine's speed still moves by 10 to 20 % between runs, so only the larger differences mean something.

## Whole solves

Chips, 30 in the pot, 60 / 15 / 35 behind, bet 50 % or all-in and one all-in raise; on a flop only all-in afterwards. Board Qh9c5d(2s)(7h). Milliseconds for a round, 4 threads; in brackets
seconds until nobody can gain 0.3 % of the pot. Rows: `rows.jsonl`; medians of 3, the wide flop one run. "Main" is `c937b0ece`: main of that day with the first four-player branch, which is the same for three players;
"without" and "with" are this branch, which has the walk of `theta-multiway-walk-0101` too; GTOpen is 1.133.1 (`9d951ccdb`).

| Spot | Hands each | GTOpen | Main | Without pairs | With pairs |
|---|---|---|---|---|---|
| River | 6 to 9 | 0.04 | 0.09 | 0.10 | 0.10 |
| River | 28 to 44 | 0.06 (0.006) | 0.07 (0.008) | 0.08 (0.009) | 0.07 (0.009) |
| River | 124 to 172 | 0.18 (0.022) | 0.47 (0.035) | 0.46 (0.034) | 0.40 (0.033) |
| River | 309 to 434 | 0.50 (0.045) | 1.30 (0.088) | 1.24 (0.069) | 0.72 (0.059) |
| Turn | 6 to 9 | 1.3 | 1.9 | 1.4 | 1.4 |
| Turn | 31 to 44 | 3.4 (0.38) | 3.4 (0.38) | 2.8 (0.32) | 2.8 (0.33) |
| Turn | 127 to 176 | 12.8 (0.74) | 20.5 (1.40) | 19.4 (1.23) | 17.0 (1.15) |
| Turn | 319 to 448 | 27.9 (1.59) | 68.5 (3.91) | 62.8 (3.62) | 44.3 (2.64) |
| Flop | 31 to 44 | 110 | 188 | 107 | 107 |
| Flop | 127 to 180 | 463 | 1,660 | 1,006 | 887 |

With short ranges nothing goes by pairs, and the times with and without are level.

Prizes (50 / 30 / 20 / 10), and bounties of 15 with them; rivers medians of 5, turns of 3, the flop one run:

| Spot | Hands each | GTOpen | Main | Without pairs | With pairs |
|---|---|---|---|---|---|
| River, prizes | 28 to 44 | 0.11 | 0.15 | 0.16 | 0.15 |
| River, prizes | 124 to 172 | 0.32 | 0.69 | 0.65 | 0.61 |
| River, prizes | 309 to 434 | 0.83 | 2.35 | 2.51 | 2.17 |
| Turn, prizes | 6 to 9 | 1.4 | 1.9 | 1.6 | 1.6 |
| Turn, prizes | 31 to 44 | 8.2 | 7.3 | 6.2 | 6.3 |
| Turn, prizes | 127 to 176 | 19.1 | 34.2 | 31.3 | 26.5 |
| Turn, prizes | 319 to 448 | 41.0 | 110.6 | 109.8 | 78.2 |
| Turn, bounties | 127 to 176 | 22.1 | 34.1 | 35.5 | 27.9 |
| Flop, prizes | 31 to 44 | 155 | | 151 | 168 (nothing goes by pairs but ends where the traverser folded) |

## Where the time of a round goes

The wide flop and the widest turn, 16 rounds on one thread. An end is one player's value for all his hands at one end of the hand.

| | Flop, 127 to 180 hands | Turn, 319 to 448 |
|---|---|---|
| All-ins before the river: on the flop | 10 % | |
| on the turn | 32 % | 23 % |
| Ends after bets on the river | 46 % | 66 % |
| Everything that is no showdown | 11 % | 10 % |
| By kind: three in / one folded / one number | 53 / 29 / 7 % | 43 / 32 / 14 % |
| Ends a round, Theta and GTOpen | 390,000 and 438,000 | 8,800 and 8,300 |
| Millionths of a second an end | 6.0 and 3.7 | 16 and 8.7 |

Both programs price about the same number of ends. GTOpen's cost less each: the gap that is left is in the showdown itself.

## One end of a hand

Millionths of a second, one thread, x86-64-v3, every end alone. The opponents' hands that are there: half, and nine in ten.

| Hands each | By pairs, three in | By four players' table, three in | By touching hands, three in | By pairs, one folded | By four players' table | By touching hands |
|---|---|---|---|---|---|---|
| 40 (nine in ten) | 3.4 | 3.7 | 5.4 | 2.5 | 3.0 | 1.6 |
| 150 | 8.8 / 11.9 | 10.1 / 14.1 | 17.1 / 23.7 | 6.0 / 7.8 | 8.2 / 11.4 | 7.0 / 9.9 |
| 400 | 21.9 / 31.2 | 28.4 / 46.8 | 64.0 / 85.8 | 15.3 / 19.7 | 23.6 / 43.9 | 31.4 / 55.3 |

And for prizes, with the sweep of `lanes.rs` that counts four ends at once (chips beside it):

| Hands each, half / nine in ten there | Three in, chips: pairs, four at once | Three in, prizes | Traverser folded |
|---|---|---|---|
| 40 | 4.2 / 4.9, 10 / 13 | 13 / 16, 20 / 30 | 2.4 / 3.3, 7 / 12 |
| 150 | 14 / 12, 32 / 38 | 28 / 34, 60 / 79 | 4.9 / 6.4, 22 / 28 |
| 400 | 22 / 32, 92 / 145 | 61 / 84, 180 / 277 | 11 / 15, 66 / 102 |

- **The four players' table** is `pairs.rs` in the same sweep: the same sums in f64, from lists of each card's hands. It would save a table, and lose half of the gain with wide ranges. (Since then one table serves both, each with its own way for a hand to enter: `../four_way_2027-01-01`, "One table of pairs".)
- **The same table in f64** took 1.2 to 1.7 times as long as in f32. So what is measured stays with the kernels before, and there is no table for it.
- **When.** A sweep of `lanes.rs` counts up to four ends by touching hands in hardly more time than one. On turns a sweep held 3.1 ends with three in and 2.2 with one folded. `ends_by_pairs` has the limits.
- Rows aligned to a cache line and all tables in one block made it 1.5 and 1.3 times as quick. Tried without gain: the traverser's hands read four at once, or in runs where no opponent ties; a walk of its own
  that lets each tied hand in once and reads at every stage, in place of the four players' walk that lets it in by parts (chips the same, prizes 10 % quicker: not worth a second walk).

## The same answers

- Every value against the kernels before, on 120 random rivers: within 2e-7 of the scale, blocked hands exactly 0 (`three_way::tests`).
- **f32 does not limit a solve.** Rounds until nobody can gain 0.1 / 0.02 / 0.005 % of the pot, before and after: four rivers of 309 to 434 hands the same to the round, four turns of 127
  to 176 within 10 (one within 30 of 480).
- **Nor does it cost rounds on turns with about 20 to 40 hands.** 12 turns with 4 sets of stacks each, what can be gained with pairs over what can be gained without, after 40 / 60 / 80 / 100 / 150 / 250 rounds: 1.00 / 1.00 /
  1.02 / 1.00 / 1.00 / 0.97 on average, give or take 0.01 to 0.03. A single spot moves by about 8 % either way (16 to 18 % after 150 rounds and more).
- **Prizes:** 16 turns with 80 to 120 hands each, with pairs over without after 40 / 80 / 120 rounds: 1.00 / 1.00 / 1.01, give or take 0.01.
- EVs and gains are measured by the kernels before.

*Why code was taken.* GTOpen's table is small, does one thing, and a version of our own would be the same table again. It is rewritten to Theta's names and sweep; credit in the file and in `NOTICE`.
