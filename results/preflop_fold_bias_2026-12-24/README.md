# The preflop fold bias, 2026-12-24

The owner, 2026-12-24: "yes fix the preflop fold bias". Found by the second review of `results/preflop_fuzz_2026-12-24` ("What the
excess does to the values"). Engine: the enumerated preflop solver with the bunching effect, its default. Before the first
edit comes a list of what a change touches: `TOUCHES.md`.

**Result.** The last player's fold share was 2.4 points from dealt cards at common decisions of tables of 7 to 9 (worst 15), and
is 0.05 now; seats' EVs were 1.2bb per 100 hands off on average (worst 9.5) and are within the noise of the check, 0.1. The
form the review proposed would have left 0.5 points and 0.4 to 0.5bb.

## The maths

A decision of player `d`, seen by another player who holds class `h`. The players `F` have folded before it, with fold ranges
`phi_j`. With hands dealt from one deck, `d` takes action `c` (range `R_c(x)`, their reach times the action's frequency) with

    P(c | h, F folded) = sum_x R_c(x) co(h, x) M_F(h, x)  /  sum_c' sum_x R_c'(x) co(h, x) M_F(h, x)

`co(h, x)` is how often the two classes are dealt together and `M_F(h, x)` how much likelier `F` folds with those four cards gone. The
fold is one of the `c'`: **the same factor stands on both sides.**

| End | right weight | before | proposed form | now |
|---|---|---|---|---|
| last player folds | plain times the folders' factor on that player's range | plain | plain | right, by the decision |
| two-way showdown | the same factor on the calling range | the factor divided by its mean over all hands | plain | right, by the decision |
| showdown after a third player raised and folded, three-way showdown, all three with side pots | the factor on two ranges at once | plain | plain | one factor per decision; that one folder's cards can block two ranges at once is left out |
| value of a two-way showdown | whom the class meets and the board, given all who folded | so | so | unchanged |
| value of a three-way showdown | the same | plain equities | plain | unchanged (`results/bunching_3way_2026-12-22`) |

Before, the call had the factor and the fold had none. Dividing by the mean over all hands is right only where the last player still has all
hands (a blind who has not acted); a raiser or limper facing a re-raise has mostly strong ones, which folders leave in the deck more
often. So their calls weighed too much, and the fold, which is the rest, too little.

The **proposed form** divides by the mean over the hands that are there: the call is counted as if nobody had folded, like the fold. Both sides
agree again, but on the wrong number: it leaves out that the player holds strong hands more often. It is also wrong where the
old engine had every class right, at a blind who faces a first all-in (its totals were off there too).

**What was built** (`crates/theta-preflop/src/nash/tilt.rs`): the ends count classes by the plain tables, and each decision weighs all its
actions, the fold too, by the folders before it. For the factor, `M_F(h, x)` is taken as `s(h) s(x)`, `s(x) = prod_j P(j folds | x
dead) / P(j folds)`: `s(h)` cancels, `s(x)` costs nothing to compute, no further table is needed. The exact `M_F` was tried and is no closer
to dealt cards (below). Side pots, ICM, tournament ICM, FGS, bounties and satellites are payoffs of the ends and take part in no
weight. The enumerated engine values no flops: a hand not all-in is checked down.

**By the formula now** (folders independent of each other): the shares of every action with two ranges in the pot, and that all shares add up. With many folders "independent" is
not exact: after seven folds the big blind raises 48.7 % against a small blind's limp by the engine and 50.9 % by dealt cards. HRC's
bookkeeping check is strict again, everywhere, and the code that loosened it is gone. **Approximate:** folders independent; the last
two rows of the table; EQ, and so EQR, by the plain tables.

## Forms compared on dealt cards

`examples/bunching_dealt.rs`: every seat gets a hand, the folders too (own cards, boards and showdowns; the tree and the payoffs are the
engine's). 200,000 deals a decision, drawn from the players' ranges; whole hands: 6 million deals each. 55 random hands, 30 with 7 to 9 players and 25
with 4 to 6; stacks 8 to 60bb, equal and unequal; ante none (14 hands), big blind 1bb (24), 0.125bb from every player (17); all-in or fold (14), 2.2bb with limps and
one call (19), 2.2bb and 3x with calls (11), 2bb, 3x, 2.3x (11); two (30) or three (25) players in a pot; chip EV (40) and ICM 50/30/20 (15); 60 iterations. Decisions
of the player who ends the hand: per hand the three commonest where they have put chips in and the two commonest where not, and up to
three rare ones (reached less than once in 1,000 hands). All forms are held to the same strategies, those of the new engine, and to the same cards.
"Before" was checked against the base commit's program on two hands: the same digits.

Shares in points, values in % of the pot, distances as means of absolute values:

| decisions | | fold | worst | bias | call | raise | raiser's value | worst | last player's value |
|---|---|---|---|---|---|---|---|---|---|
| common, 7 to 9 players | before | 2.36 | 15.1 | -1.44 | 2.75 | 1.29 | 0.95 | 5.5 | 0.96 |
| 129 decisions | proposed | 0.51 | 5.2 | +0.50 | 1.26 | 1.45 | 0.43 | 2.0 | 0.39 |
| | **now** | **0.05** | 0.3 | -0.01 | 0.13 | 0.15 | 0.16 | 1.1 | 0.15 |
| | noise | 0.03 | | | | | 0.15 | | |
| common, 4 to 6 players | before | 1.45 | 9.8 | -0.48 | 1.62 | 1.11 | 0.66 | 3.9 | 0.68 |
| 104 decisions | proposed | 0.30 | 2.9 | +0.29 | 0.95 | 1.34 | 0.34 | 1.6 | 0.34 |
| | **now** | **0.04** | 0.3 | -0.01 | 0.10 | 0.11 | 0.16 | 0.6 | 0.16 |
| | noise | 0.03 | | | | | 0.15 | | |
| rare, 7 to 9 players | before | 4.81 | 41.1 | -4.67 | 5.02 | 3.23 | 0.91 | 9.6 | 0.77 |
| 64 decisions | proposed | 0.54 | 4.4 | +0.37 | 0.53 | 2.69 | 0.35 | 5.6 | 0.32 |
| | **now** | **0.11** | 0.5 | -0.04 | 0.12 | 0.37 | 0.18 | 1.2 | 0.17 |
| | noise | 0.04 | | | | | 0.10 | | |
| rare, 4 to 6 players | before | 3.60 | 23.3 | -3.45 | 3.86 | 2.90 | 0.93 | 9.4 | 0.85 |
| 52 decisions | proposed | 0.77 | 11.9 | +0.71 | 0.93 | 2.76 | 0.40 | 5.6 | 0.38 |
| | **now** | **0.11** | 0.9 | +0.01 | 0.15 | 0.38 | 0.13 | 0.6 | 0.12 |
| | noise | 0.05 | | | | | 0.11 | | |

(Raises: only where the last player may raise; at rare decisions 4 and 6 of them.)

Seats' EVs at the start of the hand, bb per 100 hands, mean distance over the seats:

| hands | before | proposed | now | bunching off | noise |
|---|---|---|---|---|---|
| 7 to 9 players, 30 | 1.24 (worst 6.4) | 0.49 (3.0) | **0.12** (0.6) | 0.65 (3.7) | 0.11 |
| 4 to 6 players, 25 | 1.18 (worst 9.5) | 0.39 (2.2) | **0.17** (0.8) | 0.49 (2.6) | 0.13 |

So before the fix the seats' EVs were further from dealt cards with the bunching effect on than off.

Also tried: the folders' table with the exact `M_F` on the fold ends as well, instead of tilts. At the last decisions as good (0.03 to 0.12 points), but
0.8 to 1.3bb per 100 hands off for the seats: a table can know only one set of folders, and every decision on the way up needs its own.

## Full tables: how far ordinary ranges move, and which way

Eight and nine players, equal stacks of 15, 25 and 40bb, big blind ante 1bb (posted after the blind), chip EV, opens to 2.2bb or all-in, re-raises
all-in, one caller of an open, at most three players in a pot; 200 iterations before and now, and the **Monte Carlo engine** on the same trees (50 million deals, every seat
dealt a hand, no bunching model). First in, % of hands played, before / now / Monte Carlo:

| | U9 | U8 | U7 | LJ | HJ | CO | BTN | SB |
|---|---|---|---|---|---|---|---|---|
| 8 players, 15bb | | 13.8 / 13.0 / 12.9 | 15.9 / 14.7 / 14.4 | 18.2 / 16.8 / 16.7 | 21.9 / 19.9 / 19.6 | 27.9 / 24.8 / 24.4 | 35.1 / 31.3 / 30.8 | 74.5 / 67.9 / 67.2 |
| 8 players, 25bb | | 16.8 / 15.4 / 15.5 | 18.8 / 17.2 / 17.0 | 21.4 / 20.2 / 19.1 | 25.0 / 23.1 / 21.9 | 30.3 / 28.1 / 27.6 | 38.9 / 34.9 / 34.2 | 75.6 / 70.1 / 69.1 |
| 8 players, 40bb | | 24.6 / 22.9 / 22.2 | 26.7 / 25.0 / 23.8 | 29.9 / 28.1 / 27.1 | 33.1 / 31.2 / 29.5 | 38.7 / 35.9 / 34.5 | 47.4 / 43.3 / 42.4 | 82.0 / 79.1 / 76.4 |
| 9 players, 15bb | 12.8 / 11.9 / 11.8 | 13.8 / 13.1 / 12.7 | 15.4 / 14.4 / 14.0 | 18.8 / 16.5 / 16.4 | 22.1 / 19.5 / 19.6 | 27.9 / 24.8 / 24.6 | 35.0 / 30.8 / 30.7 | 74.2 / 67.9 / 67.4 |
| 9 players, 25bb | 15.1 / 14.4 / 13.6 | 16.8 / 15.3 / 15.3 | 19.7 / 17.3 / 16.8 | 22.1 / 19.6 / 18.9 | 25.3 / 22.5 / 21.7 | 30.8 / 27.4 / 27.2 | 39.4 / 34.8 / 34.3 | 76.5 / 69.4 / 68.3 |
| 9 players, 40bb | 22.4 / 21.2 / 19.1 | 24.0 / 23.1 / 21.7 | 26.9 / 25.3 / 23.3 | 29.9 / 27.9 / 26.3 | 32.0 / 30.5 / 29.1 | 38.2 / 35.4 / 33.7 | 47.5 / 44.1 / 42.6 | 83.0 / 75.9 / 75.9 |

**The default's opening ranges were too wide**, by 1 to 2 points early, 4 on the button and 5 to 8 in the small blind. They open less now.

| distance to Monte Carlo | before | now |
|---|---|---|
| share folded or checked, first in (45 decisions) | 3.4 points | 0.8 |
| facing an open (192) | 1.6 | 1.1 |
| facing calls and all-ins, the player's first action (521) | 0.8 | 0.3 |
| the big blind's EV, bb per 100 hands | -10.3 to -12.6 | -1.7 to +0.9 |
| the other seats' | up to 5.3 | up to 0.5 |

How much play changes, by decision (weighted by how often it is reached, worst in brackets, points of the fold share): first in 1.6 to 2.2 (4.1 to 7.2); facing an open
1.8 to 2.8 (8.1 to 15.3); facing a re-raise 0.6 to 1.4 (2.5 to 26.2). Part of it is close hands after 200 iterations: the largest gain left was 0.08 to 0.39 chips before and
0.10 to 0.27 now (1bb = 100). `tables.txt` has every table.

**Where it is further from Monte Carlo:** the small blind's calls of an early open. K7o, Q8o, J8o and the like folded in the new solve and called in the other two, 7 to 10
points. Monte Carlo is the nearer one there. The engine's values are right, but such ranges converge slowly: facing a U7 open the small blind folds 40.2 % after 150 iterations, 34.9 %
after 450, and 23.4 % in Monte Carlo (corrected on 2026-12-25 by the independent review, which measured these). By 600,000 dealt hands per class (`class_values.txt`) the engine's value of those calls is right to 0.5 chips, 0.005bb, and it is
negative or close to nothing: -4.9 for K7o by the engine, -4.8 dealt, against an open from the first seat. Monte Carlo has some 20,000 deals
per class there, about 2 chips of noise. Pairs are the exception: 77 is worth 0.03 to 0.06bb less than the engine says, where three players can see a showdown: the
plain three-way equities, unchanged.

The EVs, before to now, bb per 100 hands (`tables.txt`; the same six tables). Up to Monte Carlo's noise this is how far the old EVs were off:

| | U9 | U8 | U7 | LJ | HJ | CO | BTN | SB | BB |
|---|---|---|---|---|---|---|---|---|---|
| 8 players, 15bb | | -3.1 | -2.7 | -2.5 | -2.2 | -1.7 | -0.3 | +1.7 | +10.8 |
| 8 players, 25bb | | -4.0 | -3.3 | -2.8 | -2.5 | -1.5 | 0.0 | +2.0 | +12.0 |
| 8 players, 40bb | | -4.4 | -3.8 | -2.8 | -1.5 | -0.9 | +0.7 | +2.9 | +9.8 |
| 9 players, 15bb | -3.0 | -2.8 | -2.7 | -2.4 | -2.0 | -1.4 | +0.1 | +2.0 | +12.1 |
| 9 players, 25bb | -3.5 | -3.5 | -2.8 | -2.6 | -2.0 | -0.9 | +0.4 | +2.4 | +12.5 |
| 9 players, 40bb | -5.1 | -3.9 | -3.2 | -1.9 | -0.9 | -0.1 | +1.6 | +3.9 | +9.6 |

Fewer players, fewer folders: with three or four the goldens move by 0.14 % of a stack in EV and 0.7 points in a frequency at most (below). Two players: nothing.

## Speed

Release builds, one thread, busy machine, CPU seconds of 100 iterations, twice each: 6 players 25bb, two in a pot, 2.2bb: 9.3 and 9.0 before, 8.3 and 8.6 now; 9 players 15bb all-in
or fold: 21.7 and 20.9 before, 21.1 and 21.3 now. Largest gain left after 100 iterations: 1.87 chips before, 1.16 now; 0.011 and 0.010. The time is the folders' tables, as before; the tilts replace the
second set of class weights. Only these two; timings on a quiet machine and longer runs to a target are owed.

## GPU

The Metal kernel of this engine computes the three-way updates and knows neither tables nor tilts; the CPU applies both to either device's results.
No kernel changed, `Batch` and the CPU twin neither. Raise trees with bunching are refused as before, with the reason. `the_gpu_is_handed_plain_work` holds the
updates handed over, and what comes of them, to those of the same strategies with bunching off, bit for bit. CubeCL has no kernel for this engine. **Owed on
the Mac:** `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- nash_gpu`.

## Old answers

The enumerated engine writes no solved hands: `save` is refused for it, the app keeps the setup and solves again. A live session lives in one process. The solve
cache's key has the size and time of the program, so a new build never answers from an old one's. Exports written before keep their numbers.

## Goldens

Recorded with `GOLDEN_UPDATE=1`, then compared again. Largest changes, before to now:

| case | EV | a frequency, points |
|---|---|---|
| API `nash_fgs_depth1` | 15.518 to 15.504 (prizes 100) | 0.45 |
| `nash_pushfold_3way_icm` | 25.741 to 25.731 (100) | 0.11 |
| `nash_eq_eqr` | 8.160 to 8.150 | 0.49 |
| `gui_nash_session` | 9.850 to 9.844 | 0.65 |
| `nash_pushfold_bunching` | 11.775 to 11.760 | 0.10 |
| `nash_splash` | 19.974 to 19.954 | 0.21 |
| `study_modes` | 816.08 to 814.97 (chips 3,600) | 0.66 |
| CLI `nash_pushfold_json`, `nash_splash` | 26.570 to 26.564; 20.400 to 20.381 | 0.23; 0.1 |
| CLI `ops_json`, `docs/operations.md` | the `bunching` argument's description | |

No golden of HRC mode, Monte Carlo or postflop changed.

## Checks

- **Unchanged, to the last byte:** strategies, EVs and gains of a 6-player raise tree with bunching off and of a heads-up hand, base commit against now. HRC's fixtures
  (`nash_fixtures`, 19) pass as they are. No Monte Carlo, FGS or realization code was touched.
- **The new tests fail without the fix:** the base engine in `tests/dealt.rs`: seats 5.0, 4.6 and 3.7 chips off (allowed about 2 to 2.3), calls 4.1 to 8.6 points too frequent (allowed 1), the raiser's value up to 44 chips.
- Tests replaced, not dropped: `loose_check_is_bounded`, `the_excess_is_only_the_folders_conditioning` and `the_bound_grows_with_the_folders` tested the loose check,
  which no longer exists; `an_excess_is_an_error` and `the_weights_are_the_plain_tables` hold every node to the strict one.
- **Not run:** planted faults in the new code (a script was begun and stopped); 101 of the 120 test programs of theta-api and theta-cli, mostly postflop; Metal.
- **Run:** theta-preflop, the library and all 33 test programs; theta-api `golden_api`, `merged_pairs`, the library and 14 more; theta-cli `golden_cli` and the program; clippy on every target of theta-preflop: nothing in the
  new code; check-arch --strict, check-docs and both scans clean.
- The forms compared were built in a copy that is not in the repository; `dealt.jsonl` has every line of before, proposed, now and off.
