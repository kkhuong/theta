# The betting rules after the flop, written once (2026-12-29)

`crates/theta-postflop/src/betting_rules.rs` has who acts next, who may raise, the sizes, a live game's caps and what an action does. The 2-way builder, its
counter and the builder for 2 to 4 players ask it; each had its own copy. No tree changed by that; four rules were corrected after it (below).

## What could have gone wrong, and what would notice

| Touched | Silent error | Noticed by |
|---|---|---|
| Rounding (millionths of a chip 2-way, hundredths or finer 3+ way; Pio's doubles) | a size a unit off | `Chips`: each tree keeps its own roundings; `tests/pinned_trees.rs` |
| Count against build | memory estimates off | both use the same `play` and `deal`; pinned counts, and the debug assertion that `meta_bytes` is exact |
| Smallest raise (none 2-way without caps, as Pio) | other raises | `Limits::any_raise`; pinned trees |
| Short all-ins (TDA 49-A) | a raise too many or too few | `tests/multiway_tda_raises.rs`, unit tests |
| Order of the actions (saves, locks) | rows swapped | the hashes read actions in order |

Not touched: payoffs, storage, GPU kernels, saves. They read the finished tree. `reference/fuzz` stays written apart.
Play (`theta-play/src/rules.rs`) keeps its own: it checks a player's move against a range of amounts, keeps a log, and has blinds, antes and before-the-flop
streets; only the "may raise" line is common, and calling it would take more lines than it saves.

## Checked

- 3,000 random trees (1,500 2-way, 500 each with 2, 3 and 4 players in the other builder), hashes recorded before: all the same. Once more with another
  seed and 44,000 trees, old code against new: all the same, estimates of nodes, entries and memory too.
- Time, medians, old and new alternating, one machine with 4 cores: 2-way flop tree of 6.8 million nodes, 7 runs of a median of 5: 797 to 758 ms. 3-way flop
  tree of 5.8 million decisions, 3 runs: 2,604 to 1,753 ms (fewer lists copied per action), measured one small edit before the last.

## Where the two builders differed

Two players, whole chips. The smallest case of each is in `tests/betting_rules.rs`, `where_the_builders_differ_and_where_they_did`; elsewhere 300 random menus give the same tree.
A river, 100 in the pot:

| Case | 2-way | 2 to 4 players | Right |
|---|---|---|---|
| Menu 50, 25 % | 50, 25 | 25, 50 | the same game |
| Bet 100, raise 10 %, no caps | 130 | 200 | 200 by TDA; 130 is Pio's, documented |
| Bet 100, raise 0 %, `min_bet` 1 | no raise | 200 | open: no document says |
| Bet 100, raise 10 %, `min_bet` 1, stacks 150 | **no raise** | all-in 150 | all-in 150: TDA allows it for less |
| Bet 100, raise 10 %, `min_bet` 1, `allin_threshold` 0.1, stacks 230 | **200, leaves 30 of 400** | all-in 230 | all-in: "leaves less than this fraction behind becomes all-in" |
| Bet 100 %, unit 5, `max_bet_total` 42 | 40 | **42** | 40: totals are multiples of the unit |
| Bet 75 %, `allin_threshold` 0.2, stacks 1,000 and 100 | all-in 100 | **75** (100 from the short stack) | 100: chips the opponent cannot call do not change the game |

The builder for 2 to 4 players has no raise sizes by level; the test gives both one list for every level.

## Four of them corrected (2026-12-30)

(a) A raise of the menu is all-in for less where the smallest raise is more than the stack. (b) `allin_threshold` is asked of the size really played, after the
smallest raise, the unit and the caps. (c) It looks at what the deepest opponent still in can call. (d) A largest bet is rounded down to a whole unit for a size;
an all-in is held to it as typed; one below a unit is refused in words. 2-way trees without caps are the same to the bit, as Pio's.

- Which trees move: 270 of the 3,000, listed with the rules that move them in `moved.tsv`. 2-way: (b) 4, (d) 37. Builder for 2 to 4: (c) 163, (d) 63, (c) and
  (d) 1, (b) and (c) 2. Of 44,000 with another seed 4,297, (a) in 12 of them. Found by switching each rule on alone and together in a trial build: with all off
  it makes every old tree, and each moved tree is reached by the rules named and by nothing else.
- That comparison caught a mistake in the first version, which the 3,000 did not: a 2-way raise of 0 % with a threshold is all-in where a call leaves little.
- Files: a `.theta` file holds every line and a fingerprint of the tree, so one solved with the sizes of before is refused ("solved on another tree", solve it
  again): `tests/betting_rules.rs`. A `.cfr` with Theta's settings has a digest since 2026-12-26; an older one is now refused also where a largest bet, or caps
  and a threshold, stand beside amounts that are not whole chips, because the format cannot show the difference.
- `theta-study`'s auto sizing asks the tree (`tree::size_played`) instead of its own copy.
- Stays apart, not asked for: menu order, Pio's smallest raise, a raise of 0 %.

## The smallest bet is rounded up to the unit (2026-12-30)

`min_bet` 5 in steps of 2 was 6 in 2-way trees and 5 in the builder for 2 to 4 players. It is 6 in both, as a largest bet of 5 is 4: rounded up to the unit first,
then to `bet_increment` (with an increment of 1 a 2-way tree played 5 too). Each builder rounds it where it makes its `Limits`.

- Which trees move: 14 of the 3,000 (`moved_min_bet.tsv`), all with a `min_bet` that is no multiple of the unit; 2-way only where an increment stands beside it.
  206 have such a `min_bet`; in the others a full raise, a cap or the menu decides.
- That list caught a mistake: a `min_bet` of 1 is three units of a third, not four (counted in the increment's units it was a millionth more).
- Files: `.theta` files (2-way, more players) are refused by their decisions; a `.cfr` without a digest where the amounts are not whole chips too.
- The fuzz referees have the rule in their own words, and their spots a `min_bet` of 1.5.
