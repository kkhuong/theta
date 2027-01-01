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
