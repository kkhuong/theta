# Three players: ends of a hand counted by the weights of pairs (2027-01-01)

The method: `docs/reference/multiway.md`, "Three players, many hands" (`showdown/three_way.rs`). Intel Xeon at 2.1 GHz, 4 cores, every build for that processor, nothing else
running; the machine's speed still moves by 10 to 20 % between runs, so only the larger differences mean something.

## Whole solves

Chips, 30 in the pot, 60 / 15 / 35 behind, bet 50 % or all-in and one all-in raise; on a flop only all-in afterwards. Board Qh9c5d(2s)(7h). Milliseconds for a round, 4 threads; in brackets
seconds until nobody can gain 0.3 % of the pot. Rows: `rows.jsonl`; medians of 3, the wide flop one run; "main" and the
flops are from an earlier run than the wider rivers and turns, which were timed again when the limits of `ends_by_pairs` were set (the flops gain from that too, not timed). "Main" is `c937b0ece`: main of that day with the first four-player branch, which is the same for three players;
"without" and "with" are this branch, which has the walk of `theta-multiway-walk-0101` too; GTOpen is 1.133.1 (`9d951ccdb`).

| Spot | Hands each | GTOpen | Main | Without pairs | With pairs |
|---|---|---|---|---|---|
| River | 6 to 9 | 0.04 | 0.09 | 0.10 | 0.10 |
| River | 28 to 44 | 0.06 (0.006) | 0.07 (0.008) | 0.08 (0.009) | 0.07 (0.009) |
| River | 124 to 172 | 0.28 | 0.47 | 0.60 | 0.47 |
| River | 309 to 434 | 0.62 | 1.30 | 1.22 | 0.93 |
| Turn | 6 to 9 | 1.3 | 1.9 | 1.4 | 1.4 |
| Turn | 31 to 44 | 3.4 (0.38) | 3.4 (0.38) | 2.8 (0.32) | 2.8 (0.33) |
| Turn | 127 to 176 | 12.5 | 20.5 | 18.0 | 15.2 |
| Turn | 319 to 448 | 27.0 | 68.5 | 59.2 | 40.3 |
| Flop | 31 to 44 | 110 | 188 | 107 | 107 |
| Flop | 127 to 180 | 463 | 1,660 | 1,006 | 887 |

With short ranges nothing goes by pairs, and the times with and without are level.

Prizes (50 / 30 / 20 / 10), and bounties of 15 with them; medians of 3, the flop one run:

| Spot | Hands each | GTOpen | Main | Without pairs | With pairs |
|---|---|---|---|---|---|
| River, prizes | 28 to 44 | 0.11 | 0.15 | 0.16 | 0.15 |
| River, prizes | 124 to 172 | 0.40 | 0.69 | 0.86 | 0.58 |
| River, prizes | 309 to 434 | 0.94 | 2.35 | 1.95 | 1.00 |
| Turn, prizes | 6 to 9 | 1.4 | 1.9 | 1.6 | 1.6 |
| Turn, prizes | 31 to 44 | 8.2 | 7.3 | 6.2 | 6.3 |
| Turn, prizes | 127 to 176 | 15.9 | 34.2 | 28.8 | 22.0 |
| Turn, prizes | 319 to 448 | 33.5 | 110.6 | 93.7 | 51.5 |
| Turn, bounties | 127 to 176 | 17.8 | 34.1 | 29.8 | 22.2 |
| Flop, prizes | 31 to 44 | 155 | | 151 | 168 (nothing goes by pairs but ends where the traverser folded) |

**In the one loop** (`street.rs`, which took the place of the walk these rows were measured in) eleven of these spots were timed again beside the walk before it: turns level or up to 20 % quicker, rivers between 17 % quicker and 19 % slower, as
much as two runs of one build differ.

**Against main with the one loop**, both built the same way and run in turn, on another machine (Intel Xeon at 2.6 GHz, 4 cores). Milliseconds for a round, 4 threads, the quickest of 7 runs (AVX2) and of 5 (portable):

| Spot | Hands each | AVX2: main | AVX2: this branch | Time | Portable: main | Portable: this branch | Time |
|---|---|---|---|---|---|---|---|
| Turn, chips | 127 to 176 | 22.0 | 19.3 | 88 % | 28.1 | 24.3 | 87 % |
| Turn, chips | 319 to 448 | 73.0 | 49.2 | 67 % | 96.6 | 62.1 | 64 % |
| Turn, prizes | 127 to 176 | 36.7 | 26.4 | 72 % | 51.8 | 36.0 | 70 % |
| Turn, prizes | 319 to 448 | 122.6 | 64.7 | 53 % | 178.5 | 83.1 | 47 % |
| Turn, bounties | 127 to 176 | 37.4 | 27.0 | 72 % | 54.8 | 36.4 | 66 % |
| River, chips | 309 to 434 | 1.32 | 0.80 | 61 % | 2.12 | 1.26 | 60 % |
| River, chips | 124 to 172 | 0.60 | 0.43 | 72 % | 0.80 | 0.66 | 82 % |
| River, prizes | 309 to 434 | 2.17 | 0.87 | 40 % | 4.28 | 1.42 | 33 % |
| River, prizes | 124 to 172 | 0.81 | 0.44 | 55 % | 1.50 | 0.77 | 51 % |
| Turn, chips | 31 to 44 | 4.07 | 3.91 | 96 % | 5.03 | 5.11 | 102 % |
| Turn, chips | 6 to 9 | 1.44 | 1.43 | 99 % | 1.69 | 1.68 | 100 % |
| Turn, prizes | 31 to 44 | 5.79 | 5.73 | 99 % | 9.40 | 9.46 | 101 % |

With few hands nothing goes by pairs, and the times are level; so is a turn with four players.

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

## An end by kind

Millionths of a second an end, within solves of a turn, one core, 16 rounds, two runs in turn with GTOpen's; before the limits were widened. In brackets how many of the four places of a sweep were filled.

| | GTOpen, 150 hands | Theta, four at once | Theta, by pairs | GTOpen, 400 hands | Theta, four at once | Theta, by pairs |
|---|---|---|---|---|---|---|
| One number (fold) | 2.5 | 3.6 (2.9) | 4.1 | 6.3 | 13.5 (3.6) | 9.7 |
| One folded | 3.4 | 3.8 (3.5) | 6.1 | 8.5 | 13.5 (3.7) | 15.1 |
| Three in, chips | 5.7 | 9.4 (4.0) | 8.6 | 14.3 | | 21.1 |
| Three in, prizes | 8.9 | 17.6 (3.6) | 12.1 | 15.5 to 20.6 | 64 to 68 (4.0) | 28.5 to 29.9 |
| Traverser folded, prizes | 3.6 | | 4.7 | 6.4 to 8.6 | | 10.5 to 11.0 |

- In a solve fewer of the opponents' hands are left than in the table below, which helps the pairs more than the sweeps. So more ends go by pairs than that table alone would say.
- Kind by kind the pairs still take 1.3 to 1.8 times as long as GTOpen's. Both count the same way, 8 numbers in a step. GTOpen's is written in the
  processor's own instructions (AVX2): it multiplies and adds in one, reads four of the traverser's hands at once, and clears only the rows it wrote. Theta's is plain Rust. Which of
  these makes the difference was not looked into.

**With the one table of pairs** (`pairs.rs`, shared with four players) the nine wide spots above are level with the numbers before it, and the limits of `ends_by_pairs` still sit where the times
cross. Clearing only the written rows in `by_order.rs` was tried: 0 to 2.5 % on four spots with prizes, within the noise, so left out.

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

## The estimate before a solve

- **Processor time of a round**, one core, without accuracy checks, 21 spots: 0.8 to 1.4 times the measured time, with `CHIPS` at 0.27 (0.38 before) and `SEMI_SCALE` at 0.16 (0.3). It was 1.1 to 2.2.
- **Time of a whole solve** (`est_seconds`), a check every 10 rounds, 20 spots, rivers and turns, 14 with three players and 6 with four, chips and prizes: 0.9 to 1.8 times the measured time, on 1, 2 and 4 cores alike. It counted
  three quarters of each core for large spots, where four cores are 3 to 4 times as quick as one, and one core for small ones, where they are 1.2 to 1.8 times as quick. Now half a million work units of a round
  are not shared out, and the rest is.

## The same answers

- Every value against the kernels before, on 120 random rivers: within 2e-7 of the scale, blocked hands exactly 0 (`three_way::tests`).
- **f32 does not limit a solve.** Rounds until nobody can gain 0.1 / 0.02 / 0.005 % of the pot, before and after: four rivers of 309 to 434 hands the same to the round, four turns of 127
  to 176 within 10 (one within 30 of 480).
- **Nor does it cost rounds on turns with about 20 to 40 hands.** 12 turns with 4 sets of stacks each, what can be gained with pairs over what can be gained without, after 40 / 60 / 80 / 100 / 150 / 250 rounds: 1.00 / 1.00 /
  1.02 / 1.00 / 1.00 / 0.97 on average, give or take 0.01 to 0.03. A single spot moves by about 8 % either way (16 to 18 % after 150 rounds and more).
- **Prizes:** 16 turns with 80 to 120 hands each, with pairs over without after 40 / 80 / 120 rounds: 1.00 / 1.00 / 1.01, give or take 0.01.
- EVs and gains are measured by the kernels before.

*Why code was taken.* GTOpen's table is small, does one thing, and a version of our own would be the same table again. It is rewritten to Theta's names and sweep; credit in the file and in `NOTICE`.
