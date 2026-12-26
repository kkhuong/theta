# The app as a poker player uses it: recorded answers changed (2026-12-26, branch theta-hunt-app)

What was wrong and is fixed is in the commits. This note lists every recorded answer the branch changed, by commit, with the reason. How
each was checked: the old and the new recording compared field by field, and every kind of field that differs accounted for. No strategy,
frequency or iteration count differs in any of them.

## ee52ee3e: `postflop_study_quiz_categories` (for db075e8b)

The study summary's equity and EV were means over combos alone; now they are the node's. The two players' equities add up to 100 %
(52.62 + 47.40 -> 52.76 + 47.24) and the EVs to the pot (10.1 + 9.941 -> 10.118 + 9.882). 16 numbers and sentences.

## 12f3fa83: 16 goldens and 50 answers of earlier days

An EV or an equity averaged over combos weighs each hand by how often it is dealt: its reach x the opponent's combos it leaves, for an
action's EV also x how often it takes the action. Actions, grid cells, study tables, best response totals and 3-way classes went by reach
alone, so an action's EV did not fit the range's beside it: river As7d2c9h4s, pot 100, a check taken 99.98 % of the time, 63.50 in a range
worth 42.84; 42.84 now. New fields: `ev_weight` per hand, `hand_ev_weight` per player.

Goldens (`tests/golden/expected`), numbers changed without the new fields and the EVs' `change`, and the largest, old -> new:

- models_postflop: 5 numbers, the largest actions.ev 1.015 -> 0.5981
- postflop_auto_sizing: 53 numbers, the largest actions.ev 15.81 -> 16.44
- postflop_exploit_trust_why: 178 numbers, the largest totals.gain 8.236 -> 8.4
- postflop_incentives: 38 numbers, the largest root.actions.ev 8.684 -> 8.733
- postflop_locks: 216 numbers, the largest compare.actions.ev.before 7.256 -> 7.464
- postflop_multiway: 138 numbers, the largest lines.classes.54s.ev -0.0357 -> -0.0356
- postflop_raise_levels: 336 numbers, the largest actions.ev -15.97 -> -18.84
- postflop_report: 30 numbers, the largest flops.ip.actions_after_check.ev 1.511 -> 0.756
- postflop_report_queue: 10 numbers, the largest flops.ip.actions_after_check.ev 1.827 -> 1.5
- postflop_report_settle_off: 7 numbers, the largest flops.ip.actions_after_check.ev 0.532 -> 0.394
- postflop_save_load: 99 numbers, the largest grid.QQ.action_ev -6.851 -> -5.45
- postflop_solve_node: 298 numbers, the largest actions.ev 33.62 -> 28.28
- postflop_study_quiz_categories: 152 numbers, the largest players.ip.buckets.equity 0.0586 -> 0.0563
- postflop_turn_cards: 14 numbers, the largest cards.$sample.v.actions.ev 4.752 -> 4.639
- postflop_upi: 38 numbers, the largest root.actions.ev 8.684 -> 8.733
- study_modes: 76 numbers, the largest root.actions.ev 8.699 -> 8.767

Files of earlier days (`tests/data/saves`), which the commit's message does not mention: 592 numbers in 50 of 70 answers.

| field | numbers |
|---|---|
| `root.actions[].ev` | 100 (the largest 47.09 -> 60.95) |
| cells' `action_ev` | 220 |
| cells' `ev` | 114 |
| cells' `equity` | 110 |
| cells' `icm_units` (`usd`, `cste`, `cste_pot`, `teq`), which come from `ev` | 12 each |

Nothing else in the 70 answers differs by more than the test's own tolerance (1e-6).

## 80101ed6: `tests/golden/formats.json`, two checksums (for 12f3fa83)

`cfr.read.load` and `cfr.read.nodes` are checksums of what a `.cfr` read back answers. Compared with the program from 9b0506c0, the commit
before 12f3fa83, by `compare_answers.py` on `tests/golden/files/river.cfr`: only `ev`, `equity` and `action_ev` of actions and cells, and the
new weight fields. The bytes written (`cfr.write.*`, `cfr.read_write.*`) are as before.

A branch that changes the same answers conflicts here, and neither side's checksum is right after the merge: record again with both changes
in, and prove it with the script against a program from before each.

Recorded once more after the merge of main 5f4bcacf, which changes the same two answers (8af31eb3: the players' gains of an opened `.cfr`,
0 before). Both sides proved with the script: main's program against the merged one differs only in the averages and their weights, this
branch's against the merged one only in `gain`, `worst_gain` and `weaker_side`.

## 4be5e576: `postflop_exploit_trust_why`, `postflop_report` (for aaeae502)

The parts of WHY split a difference of EVs, so they take the EVs' weight; by reach alone the parts of a kind of hand did not add up to what
it gains. `parts`, `bet_parts`, `from`, their text lines, and the new `ev_weight` per hand. Kinds, shares and frequencies are as before. A full
house's value 4.776 -> 4.753, its denial 1.049 -> 1.043; bloat -2.224 -> -2.273.

## `crates/theta-cli/tests/golden` (for 12f3fa83, b7a05552 and 0351ecaa), recorded late

The command line's own recorded texts were not in the suites run for those commits. `postflop_solve.txt`: the EVs of the three actions, 8.636 -> 8.679,
13.198 -> 13.192, 13.388 -> 13.402; with their frequencies they now give the player's 10.130, before 10.10. `ops_json.txt`: the texts of `handle`, and
`device`, `lead_raise` and `refresh` of `postflop_best_size`.

## Not changed, known

- A report's WHY over several flops weighs each flop's lines by combos, not by the deals.
- The board view of a whole preflop hand (handdata.js averageCombos) and a postflop calculation in the preflop pages (solve.js perClass) average a
  class's EVs by the player's own reach: the page has not the other ranges there. It says so above the grid.
- The river report's averages over the cards (simsreportmodel.js fromRiverNodes) weigh a card by both players' combos multiplied, without the cards they
  hold from one another: its answers carry no deals (`postflop_node` gives them with `hands` only).
- With PioSOLVER's own algorithms `postflop_exploit` refuses, so the page has no value for an action nobody takes: with several frequencies typed, in the
  nodelock panel's sliders and in the quiz it falls back (every hand takes such an action as often; in the quiz it is a mistake without a number).
