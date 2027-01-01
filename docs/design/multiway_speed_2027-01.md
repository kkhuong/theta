# Three and four players: why GTOpen is quicker, and what to do (January 2027)

[GTOpen](https://github.com/MatthewPDingle/GTOpen) (Apache-2.0) and Theta solved the same trees on the same quiet machine (4 cores, processor only), and both were
profiled and read. Nothing in Theta's solver was changed: ideas marked **tried** ran in a throwaway copy. Scripts and every row:
[results/multiway_speed_2027-01-01](../../results/multiway_speed_2027-01-01/README.md).

**In short**
- **Three players: GTOpen is up to 2.5 times quicker on turns and 2 on rivers, 4 on a flop with wide ranges.** With narrow ranges the two are level. The gap is the price of one showdown, not
  the number of showdowns, not rounds, not cores and not 16-bit numbers.
- **A new showdown kernel, tried, halves our time with wide ranges**: a wide turn is then level with GTOpen, the widest 1.3 times behind instead of 2.5.
- **Four players: with the new branch rivers are 1.2 to 1.9 times behind, turns about 3, a small flop 5.6.** Main was 3 to 37 times behind on rivers and 6 to 14 on turns.
- **One switch is nearly free:** averaging with more weight on late rounds (t^4), which Theta already uses for two players, needs 11 % fewer rounds with three.

## What to do, in order

| | What | What it brings | Work | Risk for exactness |
|---|---|---|---|---|
| 1 | t^4 averages for 3 and 4 players | **measured:** 11 % fewer rounds, 3 players (24 boards, to 0.3 % and to 0.1 %); 19 % and 6 % with 4 (4 rivers) | small: `dcfr-g4` is there, the default changes | none for the answer's quality; recorded answers move. Prizes and flops to be measured first |
| 2 | New 3-player kernel for chips: a hand is read in constant time | **tried:** a round of a wide turn 21 to 13 ms, the widest 67 to 34, a wide flop 1,524 to 828; rivers 1.5 to 1.8 times; narrow ranges nothing | middle: one kernel, its choice by range size, its tests | small. In f64 the values are the present ones to the last f32 digit. In f32 they differ by 1e-7 of the scale, and blocked hands are no longer exactly 0: keep f64 for the check |
| 3 | The same kernel for prizes and bounties | GTOpen is 1.7 to 2.8 times quicker there; expect about 1.5 to 2. Not tried | middle | as above; the order of the opponents' hands adds a second sum |
| 4 | 4 players on turns and flops: keep what two folded players block from one end to the next, count our bets once at the decision, price a flop all-in once for each pair of cards | GTOpen is 2.6 to 5.6 times quicker there; expect about half of that. Not tried | middle | small: the same counts in another order, checked deal by deal as now |
| 5 | 4 players, wide ranges: several strengths in one sweep, four hands read at once | GTOpen is 1.6 to 3.2 times quicker; expect 1.5. Not tried | large | small |
| 6 | Stop where we have folded: for chips the loss is fixed | **tried:** 5 to 10 % of a round with wide ranges, nothing with narrow ones | small | the same value, added in another order: last digits move. Not under ICM, bounties or bunching |
| 7 | All-in on the flop: price each pair of turn and river once, not in both orders | counted: 35 % of the showdowns of our flop tree are such all-ins, half of them repeats, so up to 17 % fewer. More in all-in trees. Not timed | small | none: the same board and the same hands |

1, 2 and 6 together should bring a wide three-player turn close to where GTOpen is now, and 1 with 2 is where to begin. 4 is the one that helps four players most.

## Three players, chips

Milliseconds for a round, 4 threads; in brackets seconds until nobody can gain 0.3 % of the pot. "Trial" is ideas 2 and 6 (one run; the others are medians of three but for flops).

| Spot | Hands | GTOpen | Theta | Theta takes | Trial |
|---|---|---|---|---|---|
| River, thin | 6 to 9 | 0.04 (0.002) | 0.06 (0.003) | (too short to compare) | 0.06 |
| River, middle | 28 to 44 | 0.12 (0.005) | 0.14 (0.008) | 1.2x | 0.12 |
| River, wide | 124 to 172 | 0.36 (0.027) | 0.83 (0.039) | 2.3x | 0.46 |
| River, widest | 309 to 434 | 0.68 (0.051) | 1.52 (0.088) | 2.2x | 0.92 |
| Turn, middle | 31 to 44 | 3.8 (0.34) | 3.8 (0.38) | level | 3.3 |
| Turn, wide | 127 to 176 | 12.4 (0.76) | 21.3 (1.37) | 1.7x | 12.9 (0.95) |
| Turn, widest | 319 to 448 | 26.4 (1.52) | 67.4 (3.89) | 2.5x | 34.1 (1.84) |
| Flop, middle | 31 to 44 | 84 (10.2) | 200 (14.7) | 2.4x | 140 |
| Flop, one suit, middle | 31 to 44 | 36 | 64 | 1.8x | 50 |
| Flop, wide | 127 to 180 | 381 | 1,524 | 4.0x | 828 |

- **Prizes** (ICM), a round: river wide 2.0x, widest 2.3x; turn middle level, wide 1.7x, widest 2.8x. **Bounties**: river wide 1.7x, turn wide 1.7x.
- **One thread:** turn wide 76 against 26 ms (3.0x), widest 240 against 74 (3.3x). Theta uses four cores better: 3.6 times one core, GTOpen 2 to 2.8.
- **Memory** of the solver state: wide turn 3.6 MB against 6.1, wide flop 150 against 250. Theta keeps 16-bit numbers by default, GTOpen 32-bit for three players. On the flop of one
  suit Theta's tree leaves out the suit twins: 17 MB against 56.

**Why GTOpen is quicker.** On the widest turn both price about 9,000 ends of the hand a round, and that is about 90 % of the time. On one thread an end takes Theta 27 millionths of a second and GTOpen 8.

| | GTOpen | Theta |
|---|---|---|
| One of our hands | reads about ten numbers, whatever the ranges | goes through every hand of the opponents that shares a card with it: twice the range, twice the work for each hand |
| Side by side | one end at a time, 8 numbers of it in one step (f32), four of our hands read at once | four ends at a time (f64), if four of the same kind are there |
| When they are not | does not matter | half of the sweeps with one player folded hold one end and gain nothing; all-ins on the flop always go one by one |
| Late rounds | the same time | quicker: fewer hands still come along. So early rounds, and flops, show the gap most |

Our four-at-a-time kernels are good when full: with one player folded they beat the trial kernel up to about 400 hands. So the new kernel should take three players in, and ends that
are alone; the present ones keep the rest. GTOpen's own kernel is still 1.3 to 2.2 times quicker than the trial with the widest ranges and on flops, so there is more to find in adding and reading hands.

## Four players, chips

Milliseconds for a round, 4 threads; in brackets seconds to 0.3 % of the pot. "Branch" is `theta-four-way-0101` at `694ee4453`, "first" the same
branch at `4519fb4e5`. Rivers: medians of three; turns and the flop: one run.

| Spot | Hands | GTOpen | Branch | First | Main | Branch takes |
|---|---|---|---|---|---|---|
| River, thin | 6 to 10 | 0.29 (0.012) | 0.33 (0.022) | 0.54 | 0.74 | 1.2x |
| River, middle | 27 to 44 | 0.69 (0.055) | 1.2 (0.11) | 2.5 | 5.8 | 1.7x |
| River, wide | 124 to 175 | 4.4 (0.33) | 8.3 (0.56) | 10.5 | | 1.9x |
| River, widest | 309 to 562 | 14.5 (1.0) | 23.7 (1.6) | 26.5 | | 1.6x |
| Turn, thin | 6 to 10 | 4.9 (0.45) | 13.7 (0.83) | 34 | | 2.8x |
| Turn, middle | 30 to 44 | 34 (5.2) | 87 (13.4) | 248 | | 2.6x |
| Turn, wide | 127 to 179 | 372 | 1,192 | 1,558 | | 3.2x |
| Flop, thin | 6 to 10 | 231 | 1,292 | 4,102 | | 5.6x |
| River, prizes: thin / middle / wide | | 0.45 / 2.7 / 38 | 1.2 / 5.8 / 60 | 1.7 / 8.8 / 63 | | 2.6x / 2.2x / 1.6x |

**Why turns and flops are further behind than rivers** (read in the branch's first version and in GTOpen; not tried):
- **Two players folded** (a quarter of the ends on a turn): what their cards block is the same for every later end and river, and GTOpen keeps it. We count it anew.
- **Costs:** it counts bets when they are made, once for a decision. A fold is then worth exactly 0 and costs nothing.
- **Flop all-ins:** each pair of turn and river once.
- **Few hands:** it takes one opponent's hands one by one (under 36 hands) and looks the other two up in constant time. The branch does so since `f9bd67559`, which is most of its last step.

## Looked at, and not worth it now

| Idea | What the numbers say |
|---|---|
| 16-bit against 32-bit numbers | the same speed in Theta (67.9 and 66.9 ms); it is for memory |
| More cores | Theta already shares the work better |
| Skipping hands nobody plays | both do; after 48 rounds 36 to 50 % of the opponents' hands still arrive. Skipping whole lines was not tried |
| Eight ends at a time | 1.1 to 1.3 times with 400 hands on this processor, if eight of a kind are there; they seldom are, and the new kernel does not need it |
| Starting from an earlier answer | not measured |

## Graphics cards (read, not run: there is none here)

| | GTOpen | Theta |
|---|---|---|
| Three players | NVIDIA. Plain f32; nearly the same constant-time formulas; a table of cards that is kept for several ends of one board; 16-bit numbers on the card; large trees in groups that share their working memory | Apple and NVIDIA. Sums in pairs of f32 for exact zeros; a hand goes through the hands that share its cards; 16-bit games are unpacked to 32 |
| Four players | NVIDIA, chips and prizes. By its own table against 16 threads: rivers for chips 0.3 to 0.8 times (slower), turns 1.7 to 3.5, turns for prizes 3 to 7, a small flop 5 | none; a plan is on the four-player branch (`four_way_gpu_2027-01.md`) |

Missing in ours: 16-bit numbers on the card (half the memory), several ends of a board in one group, the constant-time reading, and four players. GTOpen's table says the order too:
make the processor kernel quick first, and use a card for turns and flops only.

## Before the change

- **Who uses it:** the kernels are called from the walk, the check, the phases of a river and the graphics plan (`Ctx::routes`). The walk exists three times (`cfr_node`, `values_both`, `river.rs`): a stop at our own fold has to go into all.
- **What goes wrong silently:** a blocked hand that gets 1e-8 instead of 0 makes regret matching learn noise. The tests against every deal must ask for exact zeros.
- **Recorded answers** of three players move in their last digits with 2, 3 and 6, and in the third with 1.

*Source.* The constant-time sums, the pairs for short ranges, the masses that are kept and the costs at the decision are GTOpen's methods, read in `crates/solver/src/multiway` and
`multiway4` at 1.133.1. The trial kernel followed GTOpen's file `multiway/pairs.rs` step by step; its code is not in this repository.
