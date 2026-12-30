# The betting rules after the flop, written once (2026-12-29)

`crates/theta-postflop/src/betting_rules.rs` has who acts next, who may raise, the sizes, a live game's caps and what an action does. The 2-way builder, its
counter and the builder for 2 to 4 players ask it; each had its own copy. No tree changes.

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

## Where the two builders differ (not changed)

Two players, whole chips. The smallest case of each is in `tests/betting_rules.rs`, `where_the_builders_differ`; elsewhere 300 random menus give the same tree.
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

## Still a copy

`theta-study/src/spots/auto_sizing.rs`, `under_caps`: what a menu size plays under caps, with the 2-way order of the steps. It could ask `Turn::sizes`.
