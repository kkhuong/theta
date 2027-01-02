# One bet menu for any number of players (2027-01-01)

A pot of 3 to 9 players took its bet sizes in a form of its own (`allin: true`, one list of raises, no donk bets, other defaults), read by its own reader. Now
there is one type, one reader, one schema and one field in the app: the same text is the same game, decision by decision.

| | where |
|---|---|
| the sizes of a street (bet, raise by level, donk, all-in) | `theta-postflop/src/street_sizes.rs: StreetSizes` |
| which of them a decision offers, what a donk bet is, the smallest raise | `theta-postflop/src/betting_rules.rs: Turn::plays, Offer` |
| read from a call, its schema, the names in it, the defaults | `theta-study/src/spots/bets.rs: menus, schema` |
| the app's text and its fields | `web/app/js/betsizes.js`, `betsizeform.js` |

## What is the same now

| rule | with 3 and more it was | now, for any number |
|---|---|---|
| `a` among the sizes | `allin: true` | the all-in, as every bet and every raise of the street |
| donk bets | none | a bet into the last aggressor of the street before, who still has to act |
| raises by level, a player's own sizes | one list; `players[].bets` | `"60 \| a"`; under the player's name in `bets` |
| nothing typed | no bets | bets 33 and 75 %, raises 60 % |
| raises a street | 4 wagers, whatever a live game's limit says | the default 4, or one more than `max_raises_per_street` |
| the step of the chips | 1 | whole chips, or 0.01 where whole chips would move a first bet by more than 3 % |
| order of the sizes | smallest first | as typed (smallest first under a live limit, as with two) |
| `allin_commit` | none | as with two |
| the smallest raise | no-limit's | no-limit's, **now with two players too where no blinds are named** |

Refused in one sentence each: `allin` beside the sizes (it says to write `"a"`), `players[].bets`, `runout_bets` with 3 and more, `oop`/`ip` where the players
have names, a file from before.

## What the change could break, and what would show it

1. Who else uses it: both tree builders, the brute-force references, files, presets, simplify, packs, training data, tuning, Pio's commands.
2. Written twice: the sizes offered (two builders), the commit rule, the chip step, the readers. Each is one function now.
3. Wrong in silence: a tree with other sizes solves well and looks right. So: 1,212 decisions of random menus compared between a 2-player tree and a 3-player
   tree whose third player is out (`theta-api/tests/one_bet_menu.rs`, `theta-postflop/tests/betting_rules.rs`), and trees pinned by hash.
4. What must not move: every tree whose raises were legal (below), and the numbers of the 3-way goldens (none moved).

## Which trees moved

`tests/pinned_trees.rs`, 1,500 random trees of two players, before and after no-limit's smallest raise without named blinds (same / moved):

| | no live limits | live limits |
|---|---|---|
| no raise too small | 481 / 1 | 510 / 0 |
| a raise too small (0 % of the pot) | 89 / 148 | 118 / 53 |
| too big to build, counted only | 52 / 4 | 37 / 7 |

The one in the first cell has a 0 % raise in a rule for some cards, which the count by menu does not see. No tree without such a raise moved. The 1,500 multiway trees have
their sizes in the order typed now: hashed with sorted sizes, all three hashes are the old ones.

Goldens: of theta-api's only `postflop_multiway`, and there only the words of the call and its echo (`"a"` for `allin: true`), no number; `ops_json` of the command
line (the schema). The GTO Wizard preset had the rule already (its smallest bet is a chip), and a raise of 50 % of
the pot or more, the default 60 % too, is never too small.

PioSolver builds the raises poker does not allow, so Theta's tree of such a menu is another game than PioSolver's.

Planted faults: a donk bet offered into a player who has acted already fails `pinned_trees`; the multiway builder forgetting who bet last fails `betting_rules`.

## Before the flop and after it

`theta-api/tests/one_set_of_betting_rules.rs` plays 600 random spots with 2, 3 and 4 players through the rules before the flop
(`theta-preflop/src/betting.rs`) and after it: 200,127 decisions, and both allow the same checks, calls, folds, smallest and largest raises and name the same next
player everywhere. Only the order in which the sizes are listed differs.

## Met on the way

- An exact realization of 3 players ignored the smallest bet and the donk bets of its spot (`theta-postflop/src/realize3.rs`); it takes both now.
- A raise lifted to the smallest legal one is not told in the answer; the documents say it.
- Rake on a pot won by a fold: a call cannot choose it with two players either, and the default is the same. Left to the one solver.
- The flop solves inside a hand before the flop (`nash.postflop.bets`) still have a form of their own: lists by street beside `allin` and `cap`. Not changed here.

## Files

A file of 3 and more players from before is refused in one sentence (solve it again); one stays in `tests/data/saves/before-2027-01-01-menus` for that test. The 12
samples were recorded again: all 8,050 numbers their writer read from them are as before.

## The step of the chips costs nothing measurable

A flop tree built and 10 iterations, main against this, median of 5, 4 threads (a cloud machine; pot of 7 chips, where whole chips move a bet): 3 players 0.86 and
83.1 s against 0.69 and 84.0 s, 1,257 MB both (main: steps of 1, here 0.01); 2 players 0.70 and 1.78 s against 0.71 and 1.79 s (the step was the same).
