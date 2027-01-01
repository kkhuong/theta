# One loop, landing 1: two players learn in street.rs (2027-01-01)

Two players' learning walk is written once for any number of players, in `crates/theta-postflop/src/street.rs`. Two players walk there now; three and four follow in landing 2.
The trial with all of it, its numbers and the plan of the landings: the same folder on the branch `theta-one-loop-0101`.

**The same bits** as the commit before (e5a758856), every stored number, EV and gain, 1 and 4 threads: river, turn and flop in f32, 16-bit, last iterate and compact; a turn with each way of counting folded
players' cards. `cpu_speed`, BB against BTN, no ante: the pot is dead money. In the tests, against the old walk kept as their reference (`walk_before_tests.rs`): a turn in every storage,
with locks, frozen hands, decisions that stand still and incentives.

**Time**, fastest of 10 to 24 runs, old and new in turn; minus is quicker (`@0.5`: half a pot behind):

| spot | storage | 1 thread | 4 threads |
|---|---|---|---|
| river | f32 / 16-bit | +0.1 / -0.1 % | -0.4 / -0.2 % |
| turn @0.5 | f32 / 16-bit | -2.9 / -1.5 % | -1.1 / -3.0 % |
| | compact / last iterate | -1.2 / -1.1 % | -1.7 / -1.6 % |
| turn @0.5, folded cards | marginal 16-bit / exact f32 | | -3.8 / -1.9 % |
| flop @0.5 | f32 / 16-bit / compact | | -2.4 / -3.2 / -4.1 % |
| a check: river f32, turn @0.5 16-bit | | +0.3 / -1.4 % | -0.4 / -1.6 % |
| a check: flop @0.5 | f32 / 16-bit / compact | | -4.4 / -5.8 / -3.4 % |

Turn f32 and the two with folded cards first read +4.5, +10.6 and +0.2 % on short runs; the table has the longer ones. Instructions of a round on the turn, one thread: +0.08 to +0.15 %.

**What could have broken, and what would notice:** our decisions that no opponent reaches stop learning (solves stall at several % of the pot), or hands that stand still learn: both were put in on purpose, and the
comparison with the old walk failed. Compact storage's lent rivers, suit twins, dead-card rivers: the same comparison, and `pinned_answers`.

# Landing 2: two to four players of the general solver learn there too

`multiway/river.rs: Round` brings their game to the loop: what an end is worth, how a card is dealt, the all-ins of a street together, every street in phases from three players on (four went node by node before).

**The same bits** as landing 1: three players on river, turn and flop, f32 and 16-bit, chips and prizes, with suit twins and without, 1 and 4 threads (`cpu_speed`; pot 9 bb with a 1 bb ante in it). Four players: EVs and gains to the
last printed digit on two turns and a flop. In the tests, against the old walk kept as reference (`multiway/walk_before_tests.rs`): two, three and four players, side pots, prizes, suit twins, both storages, every rule but
Monte Carlo, no strategy sums, folded players' cards, a locked player whose bets nobody sees. Two players in street.rs: unchanged, to the bit.

**Time**, fastest of 12 to 20 (four players and the prizes turn: of 3, one thread); minus is quicker:

| spot | 1 thread | 4 threads |
|---|---|---|
| 3 players, river: chips f32 / prizes 16-bit | -4.3 / -6.1 % | -4.5 / -6.2 % |
| 3 players, turn @0.5: chips f32 / prizes 16-bit | -2.7 / -1.7 % | -3.5 / -1.1 % |
| 3 players, turn_mid_prizes_3 | -8.0 % | |
| 3 players, flop @0.5: chips f32 / 16-bit | | -10.5 / -10.7 % |
| 4 players: turn_thin_4 / turn_mid_4 / flop_thin_4 | -6.7 / -3.0 / -7.6 % | |
| 2 players (street.rs, f32): river / turn @0.5 / flop @0.5 | +0.2 / -0.5 % / | +0.2 / -1.6 / -0.4 % |
| 2 players, turn @0.5, 16-bit | +0.2 % | +1.1 % (median -0.9 %) |

Instructions of a round, one thread: 3 players -3.0 to -4.6 %, 2 players the same.

**Where nobody comes to our decision** each game keeps its rule (`DISCOUNTS_WHERE_NOBODY_COMES`): two players discount the regrets there, three and more leave them, as both 3-way GPU kernels do. The trial's README says why not one rule.

**What could have broken, and what notices:** suit twins no longer tied after an update (left out at first; the comparison saw it only once its board had twins, so it has now), and the two-player rule for unreached decisions: both make
the comparison fail. A solve told to stop leaves at the next card or the next end, in phases as well.

# Landing 3: the walks that measure are one walk too

What the average strategies are worth to a player, as played (`Worth::Played`) and with the best answer (`Worth::Best`), is walked in `street/measure.rs` for two to four players, one or both at once. Before, two players had `br_walk` in
two forms (node by node, a street in phases) and three and four had `values_both` in two more. The same pieces as the learning walk: `Game`, its ends, its scratch. What is new of a game is how the next card is measured (`Measured`).
`group_walk.rs` shares the deal of a card (`walked_cards`, `from_twins`, `sum_of_cards`), `rnr_walk.rs` the values of a played decision.

**The same bits** as landing 2: EVs, gains and the stored numbers by `cpu_speed` for two and three players (river, turn and flop; f32, 16-bit and compact; chips and prizes; suits reduced and not; 1 and 4 threads), and
every printed digit for four players (two turns, a flop) and a three-player turn with prizes. In the tests against the old walks, kept as reference (`walk_before_tests.rs`, `multiway/walk_before_tests.rs`). No recorded answer moves.

**Time of a check**; minus is quicker (fastest of 5 to 15; the four-player and prizes spots of 3):

| spot | 1 thread | 4 threads |
|---|---|---|
| 2 players, turn: f32 / 16-bit | +0.2 / +0.5 % | -1.1 / -0.9 % |
| 2 players: river f32 / flop compact | +0.6 / -0.7 % | +1.4 / +1.9 % (median +0.1 / -0.7 %) |
| 3 players, f32: river / turn | -3.1 / -5.5 % | -4.0 / -5.5 % |
| 3 players, flop f32 | -3.8 % | -1.7 % |
| 3 players, turn with prizes | the same | the same |
| 4 players: turn_thin_4 / turn_mid_4 / flop_thin_4 | -11 / -4 / -12 % | -14 / -4 / -10 % |

Rounds: unchanged (-2.9 to +0.0 %). The last mend: two players' turn check was 2.5 % slower on one thread at first, from lists that grew at every street and small functions no longer built in; now +0.4 % instructions.

**What could have broken, and what notices** (each put in on purpose): a best answer that deviates where a hand's play is fixed (both comparisons fail); suit twins that an opponent plays apart, not measured on their own (nine tests fail
for two players, five for three and more).

# A hand's strategy from its numbers, once

Regret matching and the average strategy (a hand's positive numbers over their total, even shares where there is none) were written out in the multiplayer solver (two), the saves, the warm start, the search for a bet's size and
theta-play's matrix game (two). All use `fast.rs: regret_match_into` or `average_into` now, `positive_shares` where a new vector is wanted. The same bits: the formula written out by hand is the test (numbers below 0, both zeros, nothing above 0, too
small for `1 / total`), and `cpu_speed` gives landing 3's for two and three players. Three players' rounds take the same time (-1.1 to +0.4 %).

Apart on purpose: `solver.rs: regret_match, average` multiply by `1 / total`, so their last bit differs; the f64 walks and the Pio session read them.
