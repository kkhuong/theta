# How many hands until a sampled preflop solve stops by itself, 2027-01-01

The rule: [solver reference](../../docs/reference/solver.md), "Until the hand has settled". One cloud machine, 4 cores, CPU, release build, 4 threads, seed 1. Ante in every spot:
1bb, posted by the big blind, ante first (`bb_ante_first`).

    cargo run --release -p theta-preflop --example mc_accuracy -- settles SPOT 4 1 [MOST_DEALS]

| Table | File | Stops at | Dealing + looking | Play off, worst / average |
|---|---|---|---|---|
| heads-up 25bb | `hu25r.tsv` | 30 million | 8 + 0 s | 1.3 / 0.6 points |
| 3 players 20bb | `p3r.tsv` | 120 million | 45 + 15 s | 1.4 / 0.5 |
| 6 players 30bb | `p6r.tsv` | 480 million | 397 + 154 s | 0.9 / 0.2 |
| final table of 6, prizes | `ft6r.tsv` | 240 million | 171 + 22 s | 2.2 / 0.6 |
| 8 players 20bb, one bet size after the flop | `p8post.tsv` | **never in practice**; ended at 120 million | 333 + 9 s | 3.7 / 0.9 |

All have raises; the first four are checked down after the flop. In `p8post` hands are grouped by class after the flop. "Play off": how often a range takes an action, against four times the
hands with another seed, at decisions the hand comes to at least 1 % of the time. `hand_pp` in the files: the same hand by hand. The times of `ft6r` are those of an earlier run on the free
machine (it found the same number of hands, not the same numbers: several threads never deal alike); its file is from a run beside other work. `hu25r`, `p3r` and `p6r` were run when a
look took four times as many new deals at each try; now sixteen times.

Also: two players with 22 and 14bb, no ante, `--postflop basic`, 1024/256/256 card groups, from the command line: settled at 120 million, 7:45 minutes beside another run.

## The gain with play after the flop (`p8post_new_deals.tsv`)

`... mc_accuracy -- deals p8post SOLVE_DEALS`. % of the pot by player; here added up, big blinds:

| New deals a player | 30 million hands: at least / at most | 120 million |
|---|---|---|
| 20,000 | 0.040 / 2.5 | 0.023 / 1.7 |
| 100,000 | 0.053 / 0.87 | 0.036 / 0.55 |
| 500,000 | 0.137 / 0.41 | 0.067 / 0.26 |
| 2,000,000 | 0.210 / 0.29 | 0.117 / 0.19 |

- The lower bound goes on rising: with 20,000 new deals it reads five times too small, not a third. A verdict that goes by it is too good for such hands.
- Four times the hands about halve the gain. By that, 0.01bb takes some 25 billion hands (from two points and one seed).

## Memory

Two copies of the first street's strategies, 8 bytes for each action of each hand class: about 8 MB for 9 players with 1,226 decisions.
