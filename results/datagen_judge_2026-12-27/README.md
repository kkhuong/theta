# Leaf-net records against a judge that shares no code

`scripts/datagen/judge.sn`: numpy and the text of the record. It ranks the hands, builds the tree, works out what every end pays (Malmuth and
Harville by recursion for a table, by an integral over arrival times for a field; bounties, side pots, rake, folded players counted
exactly) and holds the record against that. Recipes: `datagen/fixtures/judge_kinds.json`, narrow ranges (9 to 36 hands), blinds 0.5 / 1 with the
antes drawn (none, 1 bb by the big blind before its blind, or 0.125 bb by every player). 41 records, none disagrees. `judge.json` has every number. Repeated on the program after tonight's
round (commit 5d850e315): 21 records, one of each recipe but the three-way flop, none disagrees.
The records were made when ten recipes still said 6 seats with 4 or 5 players left; the recipes now say as many seats as the fewest players left. The
seats are a label beside the game there: the same numbers draw the same cards, ranges, stacks and prizes.

- **What the pot is worth, check-downs**: no strategy in them; they check cards, weights, ranking, side pots, prizes.
- **EV, best response, gains**: spots that start on the river have the whole strategy in the record, so everything the record says of it is
  worked out again.
- **Rest solved, solved again**: turns and flops. The record's strategies before the next card are held and the judge solves the rest (CFR+ over
  every deal); then the whole game from nothing. The largest difference of a range's value, % of the pot. For two players in chips it may not
  be more than the gains of both solves together, and is not; under prizes, and with three players, a game has several equilibria, and only a
  distance above 1 % would be called a fault.

Largest difference per kind, shares of the pot (the last three columns: % of the pot):

| Kind | Records | Pot worth | Check-down | EV | Best response | Gains | Rest solved | Solved again | The record's own gains |
|---|---|---|---|---|---|---|---|---|---|
| river-chips | 2 | - | 5e-08 | 3e-06 | 7e-06 | 9e-07 | - | 0.01 | 0.10 |
| river-rake | 2 | - | 4e-08 | 2e-06 | 3e-06 | 9e-07 | - | 0.03 | 0.10 |
| river-icm | 2 | 2e-15 | 4e-07 | 2e-06 | 3e-06 | 5e-07 | - | 0.22 | 0.07 |
| river-satellite | 2 | 8e-15 | 2e-06 | 1e-05 | 7e-06 | 7e-07 | - | 0.16 | 0.06 |
| river-field | 2 | 7e-14 | 3e-07 | 3e-06 | 6e-06 | 8e-07 | - | 0.01 | 0.09 |
| river-knockout | 2 | 1e-15 | 2e-07 | 2e-06 | 3e-06 | 3e-07 | - | 0.16 | 0.07 |
| river-progressive | 2 | 9e-16 | 2e-07 | 2e-06 | 5e-06 | 6e-07 | - | 0.18 | 0.07 |
| river-exact-folds | 2 | - | 6e-08 | 5e-06 | 8e-06 | 9e-07 | - | 0.00 | 0.10 |
| turn-icm | 2 | 1e-15 | 5e-07 | - | - | - | 0.25 | 0.05 | 0.09 |
| turn-progressive | 2 | 1e-15 | 2e-07 | - | - | - | 0.20 | 0.07 | 0.08 |
| turn-rake | 2 | - | 7e-08 | - | - | - | 0.00 | 0.01 | 0.10 |
| flop-chips | 2 | - | 6e-08 | - | - | - | 0.04 | 0.10 | 0.29 |
| flop-satellite | 2 | 1e-15 | 4e-07 | - | - | - | 0.05 | 0.19 | 0.21 |
| flop-field-dcfr-plus | 1 | 3e-14 | 3e-07 | - | - | - | 0.02 | 0.02 | 0.23 |
| 3way-river-chips | 2 | - | 4e-09 | 2e-05 | 5e-05 | 1e-05 | - | 0.10 | 0.25 |
| 3way-river-icm | 2 | 4e-15 | 1e-07 | 5e-05 | 5e-05 | 3e-05 | - | 0.03 | 0.17 |
| 3way-river-progressive | 2 | 2e-15 | 1e-07 | 2e-05 | 3e-05 | 8e-06 | - | 0.02 | 0.05 |
| 3way-turn-knockout | 2 | 2e-15 | 7e-07 | - | - | - | 0.06 | 0.06 | 0.37 |
| 3way-turn-chips-dcfr-plus | 2 | - | 5e-07 | - | - | - | 0.16 | 0.13 | 0.40 |
| 4way-river-chips | 2 | - | 5e-08 | 2e-05 | 1e-05 | 1e-05 | - | 0.09 | 0.27 |
| 4way-river-field | 2 | 3e-14 | 1e-07 | 6e-05 | 6e-05 | 2e-05 | - | 0.05 | 0.34 |

Found on the way: three players who split a pot of 10.00 get 3.33, 3.33 and 3.34 (whole parts of a chip, the odd one to the winner who put in
least); the judge had split it evenly, and saw it as 3e-5 of the pot.

Not judged: FGS's valuation of the next hands, folded players counted by the marginal or the separable way, three players with a rake, three-way
flops (the tables would not fit).
