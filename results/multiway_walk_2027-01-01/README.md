# Three and four players: fewer showdowns in a round (2027-01-01)

Item 6 and 7 of `docs/design/multiway_speed_2027-01.md`. Intel Xeon at 2.1 GHz, 4 cores, one thread, release builds, 16-bit numbers. The spots (`spots/`) have the ranges and
stacks of that study: 30 in the pot, 60 / 15 / 35 (/ 20) behind, no ante, no rake; 50 % or all-in on the first street, on flops only all-in after it.
`cargo run --release -p theta-api --example multiway_profile -- spots/SPOT.json ROUNDS`.

## 1. An all-in before the river is priced once per board (`multiway/runouts.rs`)

Seconds of the last of so many rounds, one run of each build, one after the other.

| Spot | Hands | Rounds | Before | After | |
|---|---|---|---|---|---|
| Flop, middle | 44 / 31 / 32 | 6 | 0.680 | 0.567 | -17 % |
| Flop of one suit, middle | 44 / 31 / 32 | 6 | 0.206 | 0.171 | -17 % |
| Flop, thin | 9 / 6 / 6 | 6 | 0.180 | 0.166 | -8 % |
| Flop, wide | 180 / 127 / 164 | 2 | 4.308 | 3.030 | -30 % |
| Flop, middle, prizes | 44 / 31 / 32 | 6 | 0.800 | 0.708 | -12 % |
| Flop, thin, 4 players | 9 / 6 / 6 / 10 | 2 | 17.77 | 16.08 | -10 % |

Turns and rivers give the same bits (fingerprint of every stored number) in the same time. Flops move in the last digits: the boards are added in another order.

## 2. A walk stops at our own fold, where that settles what we lose (`Ctx::end_for`)

Seconds of all rounds, the median of 2 (flops) or 3 runs, the builds in turn; before = with 1.

| Spot | Rounds | Before | After | |
|---|---|---|---|---|
| Turn, middle | 30 | 0.348 | 0.323 | -7 % |
| Turn, wide | 30 | 2.126 | 1.979 | -7 % |
| Flop, middle | 12 | 6.718 | 6.270 | -7 % |
| Flop, thin | 12 | 1.794 | 1.699 | -5 % |

A wide river gains about 1 % (400 rounds, median of 7: 0.337 to 0.333 s, measured by a second reader). The 27 % that stood here and in the commit's message were
wrong: they were summed from rounds printed in whole milliseconds, and such a round takes half of one (a middle turn eleven, so its 7 % are rough).
`multiway_profile` prints an exact mean now.

Prizes, bounties and bunching walk on as before. Each decision says who has folded: 8 bytes more.

## 3. What those all-ins come to is kept between rounds (`multiway/kept.rs`)

Seconds of a round, one thread, the last of 4 (4 players: of 2); before = with 1 and 2. Counting is done once, when the game is built.

| Spot | Before | After | | Counting, s | Memory, MB |
|---|---|---|---|---|---|
| Flop, middle | 0.513 | 0.372 | -27 % | 0.27 | 58 to 102 |
| Flop, middle, prizes | 0.506 | 0.329 | -35 % | 0.26 | 58 to 102 |
| Flop, thin | 0.134 | 0.093 | -31 % | 0.01 | 36 to 37 |
| Flop, 85 / 66 / 61 hands | 1.116 | 1.023 | -8 % | 0.32 | 83 to 92 |
| Flop, thin, 4 players | 13.03 | 7.81 | -40 % | 0.3 | 266 to 294 |
| Turn, thin, 4 players | 0.101 | 0.085 | -16 % | under 0.01 | 5 to 5 |

*The limits.* With 311,000 sets of hands on a turn (85 / 63 / 58) 40 rounds took 1.02 s instead of 0.86, so a showdown a board is quicker there; with 44,000 they
took a little less. With 1.3 million on a flop a round was 10 % quicker, but the tables took 61 MB and 15 rounds to pay for the counting. So: at most 1,000 sets a board.

*The estimate before a solve* counts an all-in once a board, or by its sets of hands where it is kept, and our own fold once. Seconds of processor time an iteration, one
thread: measured, the mean of 6 to 400 rounds, and said, times 0.655, this computer's own speed (`theta tune`). Before this, the thin four-player turn
was said 3.2 times too long and the middle flop with prizes 2.2 times. Four players with prizes were not tried.

| Spot (`spots/`) | Measured | Said | Said / measured |
|---|---|---|---|
| flop_mid_3 | 0.370 | 0.432 | 1.17 |
| flop_mono_mid_3 | 0.145 | 0.129 | 0.89 |
| flop_thin_3 | 0.0972 | 0.0796 | 0.82 |
| flop_65_3 | 0.816 | 1.26 | 1.55 |
| flop_mid_prizes_3 | 0.463 | 0.732 | 1.58 |
| turn_mid_3 | 0.00929 | 0.0101 | 1.09 |
| turn_wide_3 | 0.0657 | 0.0566 | 0.86 |
| turn_wide_prizes_3 | 0.109 | 0.0964 | 0.88 |
| river_wide_3 | 0.000513 | 0.000483 | 0.94 |
| river_mid_3 | 0.0000900 | 0.000107 | 1.19 |
| turn_mid_prizes_3 | 0.0141 | 0.0169 | 1.20 |
| turn_thin_4 | 0.0469 | 0.0525 | 1.12 |
| turn_mid_4 | 1.54 | 1.42 | 0.92 |
| flop_wide_3 | 3.33 | 3.16 | 0.95 |
| flop_thin_4 | 2.26 | 2.73 | 1.21 |

*How sensitive a solve is.* On the turn of `turn_solve_matches_brute_force` (KcQd7h4s, a few hands each) the kept all-ins move player A's EV by 0.014 of a pot of 30 after 40 rounds,
where without them the quick evaluator and brute force agree to the bit. So does any last digit: one range times 1.0000001, without them, moves it by 0.015, 0.005 and 0.006
(players A, B, C), and by up to 0.044 after 80 rounds. What can be gained after 160 rounds is 0.023 with them, 0.030 without, 0.024 to 0.027 in the controls. The test now values
the same strategies with both evaluators (within 1e-4).

## 1, 2 and 3 together, beside main (`f2aa0236b`)

`until.mjs`, 4 threads, one run (turns and river of three: median of 3); seconds with the building, in brackets rounds.

| Spot | to 0.3 %, main | now | to 0.1 %, main | now |
|---|---|---|---|---|
| River, wide | 0.04 (50) | 0.04 (50) | 0.06 (80) | 0.05 (80) |
| Turn, middle | 0.37 (90) | 0.32 (90) | 0.60 (140) | 0.46 (130) |
| Turn, wide | 1.51 (60) | 1.34 (60) | 2.45 (110) | 2.28 (110) |
| Turn, thin, 4 players | 2.05 (60) | 1.43 (60) | 3.44 (110) | 2.65 (130) |
| Flop, middle | 15.69 (80) | 9.57 (80) | 23.14 (120) | 15.16 (130) |
| Flop of one suit, middle | 3.24 (50) | 2.25 (50) | 5.02 (80) | 3.38 (80) |
| Flop, thin | 3.23 (70) | 2.22 (70) | 10.15 (210) | 5.49 (200) |

A fixed number of rounds: flop, wide, 20 rounds 31.1 to 23.7 s; flop, middle, prizes, 40 rounds 11.1 to 6.5; flop, thin, 4 players, 8 rounds 38.0 to 19.1; turn, wide, prizes,
48 rounds level (1.71 and 1.87 before, 1.83 and 1.71 after). 1 and 4 threads give the same numbers to the last digit (turn middle, flop thin, 20 rounds).

## Tried in a throwaway copy, and not built

One run each, some with other work on the machine.

| Idea | What came out |
|---|---|
| The two-player plan of checks (`check_timing.rs`), or a check every 10 rounds, for 3 players | 6 turns and 6 rivers: time over the ideal 32 % (every 25, today), 22 % (every 10), 23 % (the plan) to 0.3 %; 21, 22 and 24 % to 0.1 %. No clear gain |
| The first 8, 16 or 20 rounds on a quarter or an eighth of the next cards | 6 turns, each against the same averages without it: between 24 % less and 25 % more time; nothing to rely on |
| Lines none of our hands plays: keep their value, look again every 4, 8 or 16 rounds | 4 to 8 % on turns, 7 % on the middle flop, about a third on the thin flop; a wide river needs 104 rounds instead of 76 to 0.1 % |
| Averages by t^4 | about 10 % fewer rounds, as in the study |

## Recorded answers that moved (all by 2, chips only)

- `theta-postflop/tests/data/pinned_answers.tsv`: the four chip rows of 3+ players on a turn (`f32`, `16bit`, `low_memory`, `unlocked-at-20`), EVs and gains by less than 1e-6 chips.
- `theta-api/tests/golden/expected/postflop_multiway.json`: gains in the 7th digit, and the memory of the 8 bytes.

## Not measured

GTOpen beside it. Graphics cards: their kernels are as they were, and were not compared. (Its times on these spots: results/multiway_speed_2027-01-01.)
