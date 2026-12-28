# When a 2-way solve stops: every player's mistake, or the average of the two (2026-12-28)

The owner's decision (2026-12-27): every solve stops when every player's mistake is within the accuracy, two players too, and the old rule stays as a choice.
The setting is `accuracy_of`: `"largest gain"` (the default) or `"mean gain"` (docs/USAGE.md, "When it is exact enough").

## What it costs

32 2-way spots (11 flops, 11 turns, 10 rivers; 16 for chips, 8 raked, 8 with ICM; 18 in f32, 14 in 16 bits; stacks 1.5 to 10 pots), each solved to 0.5 % and to 0.3 % of
the pot by both rules, everything else as a plain call of `postflop_solve`. CPU, 4 cores (Xeon 2.3 GHz), release build, one run each. No antes beyond the pot given.

| Target | Solves that stop at the same check | Iterations more: median, worst, all together | Time more (solves of 0.2 s and up): median, worst |
|---|---|---|---|
| 0.5 % | 17 of 32 | 0 %, 55 %, 11 % | 8 %, 54 % |
| 0.3 % | 16 of 32 | 12 %, 56 %, 11 % | 11 %, 38 % |

A solve looks at its accuracy every 10 to 50 iterations, about a quarter more each time, so one check later is +25 % and two are +55 %; half the solves were past both rules at the
same check. Iterations repeat exactly; the times are one run each and good to some 10 %.

**What the average hid:** at its stop the two players' mistakes were 0.17 % of the pot apart in the median and 0.76 % at worst (target 0.5 %; 0.09 % and 0.41 % at 0.3 %). The
larger mistake was above the target in the solves that now go on: up to 1.62 times it (JsTs8h, ICM: 0.81 % and 0.05 % at a target of 0.5 %).

**Storages without averages** (`low_memory`, `compact`), whose last iterate goes up and down, were measured apart: 12 usual spots (3 flops, 5 turns, 4 rivers, chips), to 0.5 %, both
storages, the operation's own limits and spike guard (`last_iterate.mjs`, `last_iterate.tsv`). Of the 24 solves none ran to its limit and none was flagged as unstable. 19 stopped at
the same look, 3 needed 25 % more iterations (all `low_memory` flops), 2 stopped a look earlier (the looks are planned by the number that is held); all together +1 % iterations and
+1 % time. By the average, the larger mistake at the stop was above 0.5 % once (QsQd6h: 0.65 %). It can go wrong all the same: on a toy river (As7d2c9h4s, three hands a side,
asked for 0.000001 % with the early stop at 0.5 %) the average was under 0.5 % at 6 of 400 looks and the larger mistake at none in 20,000 iterations. Such a solve says so
(`run.last_iterate_note`), with the storages that get nearer.

**Under tournament prizes the accuracy bounds a player's own mistake, not the EVs.** One solve under FGS (QsQd6h, against a player model, CPU) stopped after 50 and after 400
iterations: the larger mistakes were under 0.2 % of the pot, and the in-position player's EV was 1.5 % apart; the other one can be indifferent between plays that are worth very
different prizes to him. For chips the EVs of two solves are at most the two larger mistakes apart (`theta-api/tests/ev_bound`).

By street, payoff and storage: [table.md](table.md). Every solve: [rows.tsv](rows.tsv). Again: `measure.mjs` (its head says how).

## What the change touches (the list of CLAUDE.md)

| Place | What could go wrong without an error | What would notice |
|---|---|---|
| every loop that stops on two players' gains: `run_solver_loop`, `Game::solve_with`, `realize`, Play's two, the blueprint's | one of them stays by the average | the pin tables of theta-study, theta-postflop and theta-play have every solve by both rules |
| the old rule | it no longer answers as before | the rows of the mean in those tables are the ones from before, to the bit |
| `exploitability` and `exploitability_pct`, `checks`, `accuracy_warning` | the average becomes the larger gain under the old name | the goldens: with the average as default only new fields were added |
| the solve cache | an answer by the average for a strict call | `cache/tests.rs`: `an_answer_of_the_other_rule_serves_where_it_is_as_exact`, and the reports' |
| files | an old file claims the strict rule; the fingerprint moves | `round_trip_tests.rs`: `a_file_says_by_which_rule_it_stopped`; the saved files of 2026-12-26 |
| Pio's algorithms and commands | they stop as Theta does | the pin rows `study/pio`: the same by both, and the answer says the average |
| the data generator | labels by the app's setting | `datagen_public_call.rs`: `a_solve_stops_by_the_rule_and_the_target_it_states` |
| leaf-net labels of before | mixed with new ones unmarked | `label_version` says `accuracy_of`; the ledger compares it |
| Play sessions and blueprints on disk | an old session goes on with another blueprint | a session without the setting is by the mean; each rule has its own blueprint file |
| GPU | nothing: every check of the accuracy is on the CPU | the GPU's own tests |

Under a tournament model `postflop_solve` measures both gains in the same unit, % of what the pot is worth on average to the two; the flop solves behind a preflop hand and the data
generator measure each player's in what the pot is worth to that player and always hold the larger, by either setting.

## Before the flop (nothing changed)

- Enumerated: runs its iterations out, whatever the accuracy, and reports the largest gain of a player. Hand values behind FGS and satellites (`continuation.rs`): until every player's gain is within the tolerance.
- Monte Carlo: runs its deals out, or stops at `target_ci` (how much the strategies still move); no gain is measured. (Play's own heads-up preflop blueprint stops by the setting.)
