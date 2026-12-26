# The average EV of a preflop action with three or more players (2026-12-26)

The pages show beside an action the average of its EV over the hands that take it. A hand counts there as often as it is dealt: its reach, its
combos, and how many ways the others can hold what they have shown so far (in or folded) beside it. Until 2026-12-26 the last part was missing
with three or more players. Each hand's own EV is the solver's and was right.

`measure.py THETA_PROGRAM` solves five spots and compares three weights: by reach and combos (before), by the product of what each other player's
range leaves the hand (now: `simspremodel.js`, `dealtAgainst`), and the deals themselves, counted exactly for up to two players who have acted
and dealt at random for more (300,000 a class in D, 60,000 in E). Players still to act hold any two cards and change nothing.

Stacks alike, blinds 50/100, ante 12 from every player, 300 iterations of the default engine; per action after somebody has acted that is reached in at
least 0.5 % (E: 0.2 %) of the hands; program of theta-hunt-app at 28f9955b with the next two commits.

| spot | actions | by reach: worst | mean | product: worst |
|---|---|---|---|---|
| A 3 players, 10 bb, jam or fold | 6 | 0.1174 bb | 0.0298 | 0.0011 |
| B 3 players, 20 bb, raise to 2.5 bb or jam | 9 | 0.1919 bb | 0.0467 | 0.0025 |
| C 3 players, 10 bb, ICM 50/30/20 | 5 | 0.0319 % of the table's equity | 0.0117 | 0.0003 |
| D 4 players, 10 bb, jam or fold | 13 | 0.1527 bb | 0.0513 | 0.0028 |
| E 6 players, 10 bb, jam or fold | 29 | 0.1418 bb | 0.0499 | 0.0105 |

By reach the averages were nearly always too high, most where two are in already: BB's call behind raise and jam in B read 4.951 bb for 4.759. In E
the last callers are 0.006 to 0.011 bb off by the product: four or five others have acted, and they do not make room for one another in it. A part of
that is the random deal of the count, which was not measured apart.

Tests: `crates/theta-server/tests/sims_preflop.rs` (heads-up and three players, counted exactly from the server's arrays).
