# FGS depth automatic by default: cost and independent review (2026-12-24)

Without a depth, FGS looks ahead as HRC's default rules say for the players at the table: 3 hands with 2 to 4 players, 2 with 5 to 7,
1 with more. Before, a missing depth meant 1. `"depth"` or `"depth_rules"` (CLI `--fgs 2`, `--fgs "2,4,3;5,7,2;2,10,1"`) replace it.
`depth_3way` stays 1.

## What the automatic depth costs

Release build, 4-core x86-64 cloud container, no GPU, cache off, medians of 3 runs, wall seconds. Blinds 100 / 50, an ante of 10 from
every player, payouts 50 / 30 / 20, stacks 1500, 1200, 490, 900, 1100, 700, 1300, 800 (the first N).

| Preflop solve | Depth | At depth 1 | Automatic |
|---|---|---|---|
| push/fold, 2 players, 100 iterations | 3 | 0.09 | 0.09 |
| push/fold, 3 players | 3 | 0.79 | 0.77 |
| push/fold, 4 players | 3 | 1.44 | 1.43 |
| push/fold, 5 players | 2 | 2.16 | 2.39 |
| push/fold, 6 players | 2 | 3.52 | 4.70 |
| push/fold, 7 players | 2 | 5.34 | 10.08 |
| push/fold, 8 players | 1 | 6.88 | 7.22 (the same work: noise) |
| `--tree simple`, 4 players, 100 iterations | 3 | 1.61 | 1.80 |
| `--tree simple`, 6 players | 2 | 3.70 | 4.90 |
| Monte Carlo, `--tree simple`, 6 players, 1M deals | 2 | 1.03 | 3.31 |
| Monte Carlo, `--tree general`, 7 players, 1M deals (1 run) | 2 | 3.19 | 45.73 |

Postflop, one run each: a turn (100 iterations) with 3 players at the table 1.07 -> 1.13 s, with 7 at the table 1.12 -> 2.25 s; a
3-way river (200 iterations) with 7 at the table 0.34 -> 1.31 s.

The extra time is spent once, on the values of the hand's ends, before the first iteration or deal: it does not grow with a longer solve.
It is worst with 7 players and a tree with many different ends. A stop is obeyed during it (22 ms after it was asked for, Monte Carlo
general tree). The progress says "Building the tree" for all of it, without a fraction (as before with a depth given); there is no
time estimate for preflop solves to correct.

## Independent review

By a separate agent that did not write the change, of 486d182d9 against 73b2531eb. Every place that reads an FGS equity was followed:
`nash`, `hand_config`, `tree_preview`, `bubble_factors`, `postflop_solve` (and what solves through it: reports, patterns, best size, packs),
`postflop_solve_multiway`, HRC's settings in and out, saved hands, the app's form, the CLI, `theta tune`, examples and data tools. All use the
players at the table, HRC's count, and none still takes 1 by itself; the tools that set a depth keep it. Saved preflop hands always
named their depth. theta-study may use theta-hrc (layer 3 on layer 2; `check-arch.sh --strict` 0).

| # | Finding | Done |
|---|---|---|
| 1 | Postflop files (`.theta`, `.cfr`), 3-way files and report files kept the request as it was sent. One saved without a depth, or with `depth_rules` (which postflop solves ignored), was solved at depth 1 and opened at the automatic one: a 3-way river read 27.96 / 24.89 / 20.49 for 27.40 / 26.23 / 21.11. The same when a 3-way solve goes on from a file (`load`) | Fixed: new files name the depth, old ones open at depth 1 |
| 2 | The 3-way solver took depth -1 as 0 (ICM) and 1.5 as 1, and passed over `depth_rules` that are no text | Fixed: refused, as in `nash` |
| 3 | Seats without chips in a spot's `other_stacks` counted as players: three players and two empty seats gave depth 2 | Fixed: they do not count |
| 4 | Cache: no old answer can come back (the key holds the program's build), but no depth, "auto" and the same number were different questions, and a report's `spot` was not looked at | Fixed: keyed by the number |
| 5 | `tests/fgs_depth` cost 33 CPU seconds in one test and could still skip itself | 8 CPU seconds, every table size from 2 to 10 checked, no skip |
| 6 | `docs/reference/cli.md` knew only `--fgs 2` | Fixed |

Findings 1 to 5 have tests (`crates/theta-api/tests/fgs_depth.rs`, `src/cache/tests.rs`); those of 1 to 3 failed before the fix.

Left as it is: rules that match no player count give 1, as in HRC (now said in docs/USAGE.md), and `depth_rules` win over `depth`.
`--fgs` takes the next word only when it is no flag; `theta nash` has no positional arguments, so nothing is swallowed.
