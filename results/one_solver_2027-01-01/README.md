# The two postflop solvers on the same two-player spots (2027-01-01)

What the general solver (two to four players, `multiway/`) costs against the two-player one, and where. For
[the design of one solver](../../docs/design/one_solver_2027-01.md). Nothing of this changes a solver.

**Settings.** Main at 9c9c45fb2, `--release`, Linux cloud machine with 4 cores (Xeon 2.1 GHz), nothing else running. BB against a BTN open, no ante (the
pot is dead money), chip EV, no rake: pot 1000; 2000 behind on the turn and river (bets 33 / 75 % and all-in), 3500 on the flop (bet 75 % and all-in);
raises all-in only, two bets and raises a street. DCFR in both. `THETA_TUNE=off`.

    cargo run --release -p theta-postflop --example one_solver_bench -- two|many BOARD f32|16bit full|suits|default ROUNDS
    node results/one_solver_2027-01-01/summary.mjs results/one_solver_2027-01-01/raw/rounds.jsonl

Each figure is the fastest of three runs, each the median round of 1,500 (river), 40 (turn) or 7 (flop); the flop on one thread: of two runs of 5 rounds.
The fastest, because the machine is shared: some river runs took 1.6 times as long as the same run a minute later (`raw/rounds.jsonl` has them all).

## Time of a round, ms

| Spot, threads | Storage | Two-player | General | General with the two-player showdown core |
|---|---|---|---|---|
| river Kh7d2c5s9h, 1 | f32 | 0.055 | 0.207 (3.8x) | 0.092 (1.7x) |
| | 16-bit | 0.134 | 0.304 (2.3x) | 0.179 (1.3x) |
| turn Kh7h2c5s, 1 | f32 | 15.5 | 56.4 (3.6x) | 24.8 (1.6x) |
| | 16-bit | 33.3 | 74.7 (2.2x) | 45.5 (1.4x) |
| turn Kh7h2c5s, 4 | f32 | 4.5 | 14.3 (3.2x) | 6.4 (1.4x) |
| | 16-bit | 8.8 | 19.6 (2.2x) | 11.5 (1.3x) |
| turn KsTs4s7d, suits reduced, 1 | f32 | 11.3 | 42.5 (3.8x) | |
| the same, 4 | f32 | 3.2 | 10.9 (3.5x) | |
| flop Kh7d2c, 1 | f32 | 910 | 2,387 (2.6x) | |
| | 16-bit | 1,694 | 3,359 (2.0x) | |
| flop Kh7d2c, 4 | f32 | 247 | 713 (2.9x) | 334 (1.4x) |
| | 16-bit | 463 | 895 (1.9x) | 541 (1.2x) |

A look at the accuracy (turn Kh7h2c5s, f32, 1 thread, median): 14.6 ms, general 87.3 (6.0x), with the core 42.4 (2.9x). A river fits no second thread in either.

**Memory** is the same: 20.2 and 20.4 MB (turn, f32), 10.5 and 10.6 (16-bit), 992 and 1,000 (flop, f32), 519 and 520.5 (16-bit).

## Rounds and seconds to an accuracy

Mean gain, % of the pot; looked at every 10 rounds; 4 threads; the seconds are to 0.025 %, looks left out.

| Spot | Storage | Two-player: 0.1 %, 0.025 % | General: 0.1 %, 0.025 % |
|---|---|---|---|
| river | f32 | 110, 250 (0.025 s) | 110, 250 (0.056 s) |
| | 16-bit | 120, 270 (0.038 s) | 120, 280 (0.089 s) |
| turn Kh7h2c5s | f32 | 210, 420 (1.8 s) | 200, 410 (6.0 s) |
| | 16-bit | 200, 410 (4.2 s) | 200, 420 (8.6 s) |
| turn KsTs4s7d | f32 | 160, 320 (1.1 s) | 150, 330 (3.7 s) |
| | 16-bit | 150, 320 (2.3 s) | 150, 340 (5.2 s) |
| flop Kh7h2h, suits reduced | f32 | 200, 430 (34 s) | 200, 530 (121 s) |

The flop's 530: both are at 0.030 % after 390 rounds; at round 420 the general solver's gain rises once from 0.028 to 0.031 % and then falls again. With every suit written
out it takes 440. This is not a fault of the reduced suits. Rises late in a solve are known for both solvers ([late_jumps_2026-12-24](../late_jumps_2026-12-24)), and 16 more turns with suits that swap
(f32, to 0.02 %, `raw/late_rises.jsonl`) show them everywhere; rises of more than 2 % from below 0.3 % of the pot:

| | Turns with a rise | Rounds to 0.02 % where there is none in any |
|---|---|---|
| two-player, suits reduced | 2 of 16 | 310 to 460 |
| general, suits reduced | 2 of 16, the same two | 310 to 460 |
| general, every suit written out | 5 of 16, those two among them | 320 to 460 |

With the two-player core the general solver needs the same rounds as without (turn f32: 200, 410) at the same gain to the last digit shown, in 3.0 s instead of 6.0.

## Which part costs it

Instructions of 200 rounds on the river (valgrind, f32): two-player 158 million, general 618. The ends of the hand (showdowns and folds) are 74 % of the
general solver's and about 63 % of the two-player's: 457 million against about 100. The rest is 161 against 58.

1. **The showdown core:** 32 of the 41 ms between the two on the turn (f32). Shown by putting the two-player sweep under the general loop
   (`two_player_core_under_the_general_loop.patch`, an experiment, not for landing).
2. **Several ends at once.** The two-player solver values up to four ends of a river together (`lanes.rs`, `river.rs`). Without
   (`THETA_RIVER_PHASES=0`) the turn takes 18.8 ms instead of 15.5 (f32) and 37.5 instead of 33.3 (16-bit). The general solver does so for three players only.
3. **The rest of the loop:** 24.8 against 18.8 ms (f32), 45.5 against 37.5 (16-bit).
   - A number of players known when the program is built, instead of when it runs: **nothing** (25.1 against 24.8 ms; 45.3 against 45.5).
   - The update of regrets and sums as separate loops: nothing outside the noise (24.4 against 24.8; 44.6 against 45.5).
   - Not tried alone: rows are filled with zeros before they are written (13 % of the instructions with the core) and every row is a new allocation (4 %).
     The two-player solver keeps its rows per thread. This would serve three and four players too.

## The two-player walk over a list of opponents

The other way round, and the way the design takes: the two-player walk as it is, with a list of opponents' reaches instead of one
(`two_player_walk_over_a_list_of_opponents.patch`, an experiment: the update walk of `fast.rs` and `river.rs`, at two players). `cpu_speed hu`, runs of the two in turn:

| Spot, threads, storage | Now, ms a round | With the list | Bits of every row, EV and gain |
|---|---|---|---|
| river, 1, f32 | 0.055 | 0.054 | the same |
| turn, 1, f32 / 16-bit / compact | 16.3 / 33.5 / 23.1 | 15.9 / 33.5 / 23.1 | the same |
| turn, 4, f32 / 16-bit / compact | 4.14 / 9.03 / 6.32 | 4.11 / 9.09 / 6.11 | the same |
| flop, 4, f32 | 250 | 259 | the same |

Fastest of 5 runs (one thread, river and flop) or 14 (turn, 4 threads); the medians differ by up to 11 % either way, the list more often ahead. Three players through this walk were **not** tried.

## Not measured

Graphics cards, ICM and rake, a flop with more bet sizes, a Mac (its vectors are half as wide).
