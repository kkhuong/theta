# How many hands until a sampled preflop solve stops by itself, 2027-01-01

The rule: [solver reference](../../docs/reference/solver.md), "Until the hand has settled". One cloud machine, 4 cores, CPU, release build, 4 threads. Ante in every spot:
1bb, posted by the big blind, ante first (`bb_ante_first`).

    cargo run --release -p theta-preflop --example mc_accuracy -- settles SPOT TIMES SEED [MOST_DEALS]

| Table | Seed | Stops at, million hands | Time with the looks | Play off, worst / average, points | Held against |
|---|---|---|---|---|---|
| heads-up 25bb (`hu25r`) | 1, 2, 3, 4 | 35, 35, 70, 35 | 11 to 33 s | 0.9 / 0.5, 1.7 / 0.8, 0.7 / 0.4, 1.6 / 0.6 | 4 times the hands |
| 3 players 20bb (`p3r`) | 1, 2, 3, 4 | 140, 140, 70, 35 | 31 to 100 s | 2.4 / 0.7, 1.5 / 0.6, 2.2 / 0.6, 2.4 / 0.7 | 4 times |
| final table of 6, prizes (`ft6r`) | 2, 3 | 560, 280 | 10:47, 4:04 min | 2.8 / 0.6, 3.9 / 0.6 | 2 times |
| 6 players 30bb (`p6r`) | 1 | 280 | 6:47 min | 2.5 / 0.4 | as many |
| 8 players 20bb, one bet size after the flop (`p8post`) | 1 | 1,120 | 59:19 min | 1.6 / 0.3 | as many |

All have raises; all but the last are checked down after the flop. In `p8post` hands are grouped by class after the flop. "Play off": how often a range takes an action, against a solve with
another seed, at decisions the hand comes to at least 1 % of the time. `hand_pp` in the files: the same hand by hand. "As many" hands of another seed shows how far two such solves lie
apart, not how far either is from the right play. `dealing_s` and `looking_s` both count from the start.

**With the final rule** (a move worth under 0.01bb passes, 2027-01-02; the table above is from before it): `p8post`, seed 1, looked five times and stopped at 560 million hands, 50 min beside other work
(`final_rule_8_players.tsv`): all seats can gain 0.042 to 0.079bb (and three errors of 0.0004) before the flop; the farthest move was 1.9 points, worth 0.0007bb. At 140 and 280 million only the gain kept it going. `p3r`, seed 1,
stops at the first look: 4.4 points worth 0.0079bb.

Several threads never deal alike, so the same seed can stop one doubling earlier or later. Three runs from before the upper bound had its margin of three standard errors
(`*_no_margin.tsv`, no comparison): `ft6r` at 280 million, `p8post` at 560 million (28:19 min of dealing; its bound passes with the margin too), heads-up with play after the flop
(`hu25post`) at 560 million (12:29 min). With the margin `hu25post` stops at the same place: 0.0607 + 3 x 0.0013 is under 0.1bb.

## Where two solves differ most, and what that is worth

Lines with `#` in the files. "Worth": how far a hand's two best plays are apart, averaged over the hands that changed their play. It is not what the range loses.

| Table, hands | Decision | Points | Worth |
|---|---|---|---|
| 8 players, 1,120 million | BB against U8's open and LJ's call | 1.6 | 0.062bb |
| | BB against BTN's open | 1.6 | 0.003bb |
| | BB against HJ's open | 1.2 | 0.005bb |
| | BB against U7's open and CO's call | 1.0 | 0.038bb |
| 6 players, 280 million | SB against BTN's open | 2.5 | 0.028bb |
| | SB, limped, against BB's raise | 1.5 | 0.030bb |
| | CO, opened, against SB's all-in | 1.1 | 0.151bb |
| Final table, 280 million, seed 3 | SB, all before have folded | 3.9 | 0.008bb |
| | BTN against HJ's all-in | 2.2 | 0.003bb |

The average still holds the play of the first hands; the gain at the stop counts that: 0.007 to 0.009bb for the 6 players, all seats together.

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
