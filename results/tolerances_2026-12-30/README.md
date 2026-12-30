# Small numbers: which mean one thing (2026-12-30)

1e-6, 1e-9 and 0.005 in the programs' code: 155 lines (tests, test modules, `reference/` and comments left out; the examples and the GPU checks that sit in
`src` are in it). Counted before the change, at e4a4a809. A number that means one thing in three or more places got a name; the rest stay where they are.

## Named

| Meaning | Value | Places before | Now | Why this value |
|---|---|---|---|---|
| The same chip amount, or more chips than (doubles outside `Amount`) | 1e-9 | 21: history `antes` 3; study `spots` 3, `myhands` 1, `myhands/line` 1, `models/vault` 2, `spots/auto_sizing` 1, `spots/icm` 1; postflop `solver` 2, `line` 1, `warm` 1, `tree` 5 | `theta_runtime::amount::CHIPS_APART` | a thousandth of the smallest amount that is counted |
| A whole number, written without decimals | 1e-9 | 4: play `fmt_bb`, study `fmt_num`, postflop `fmt_chips`, `child_id` | `theta_runtime::amount::is_whole` | the same |
| Not dividing by a pot, blind or bet of nothing | 1e-9 | 11, all in study: `myhands` 6, `models/vault` 3, `models/corrections` 1, `postflop` 1 | `theta-study/src/tolerances.rs` `NOT_ZERO` | below every amount there is |
| Too rare to say in a sentence | 0.005 | 5, study: `postflop` 3 (once also as 0.995), `practice` 1, `report_summary` 1 | `WORTH_SAYING` | half a percent: less reads 0 % |
| A decision that loses something | 1e-6 bb | 3, study: `myhands` 2, `practice` 1 | `LOSES` | losses are kept to six decimals |

44 places to 5.

## Left as they are

| Meaning | Value | Places |
|---|---|---|
| A given number against another given one (a file's, another form's) | 1e-6 | `hrc/compare` and `save/enumerated` (each a constant of its own), `cards/bunching`, `cards/combo_range`, `api/simslib`, `library/pack`, `preflop/named` (relative), `api/saving` |
| The same number, relative | 1e-9 | `study/resolved`, `api/datagen/form`, `api/datagen/facts`, `api/.../amounts::whole` |
| A sum of 1 | 1e-9, 1e-7, 1e-6, 1e-4, 1e-3 | one place each: below |
| A target reached | 1e-9 relative | `api/datagen/facts` 2 |
| Nothing left of a weight or reach | 1e-9 | `cards/bunching`, `study/exploit` 2, `postflop/exploit`: each of its own sum |
| A share that is the least a logarithm or a net takes | 1e-9, 1e-6 | `warm`, `auto_sizing`, `leafnet`, `leafnet3`, `play/session` |
| Agreement of two devices or two methods | 1e-9, 1e-6 | constants with names already (`AGREEMENT`, `SOLVE_EV_TOLERANCE`), GPU checks |
| Units (a nanosecond, a microsecond) | 1e-9, 1e-6 | `estimate`, `runtime/os` |
| 0.005 of something else | 0.005 | a change shown (`ladder`), the same size (`warm`), a rare seat (`nash/branch`), a small equity, a cell drawn pale (`library/export`), half a cent, a search's end |
| Kernels, `kernel.rs`, the solvers' loops | | not touched: no place of the five groups is in one |

The `.max(1e-12)` of a total of weights (about 20 places, study and preflop) is the same idea at another value; it was not among the numbers asked about.

## One meaning, different values (reported, not changed)

- The same chip amount: `CHIPS_APART` 1e-9, but 1e-6 in `study/spots/auto_sizing.rs` (`classify`: is a bet the all-in), `study/spots/icm.rs` and
  `api/postflop/multiway/filled_in.rs` (stacks given twice), 2e-6 in `auto_sizing.rs` (`menu_size`) and 5e-7 in `fmt_chips`. The all-in of `spots.rs` and `warm.rs` is within
  1e-9, that of `classify` within 1e-6.
- A whole number: 1e-9 of a chip in `is_whole`, 1e-9 of the number itself in `api/postflop/multiway/amounts.rs`.
- A loss of nothing: `LOSES` 1e-6 bb in My Hands and Practice, 1e-9 chips in the quiz (`study/postflop.rs`, `grade`), whose rule `trainer.js` has too.
- A weight of 1 that is left out of a range's text: 1e-6 in `cards/combo_range.rs`, 1e-7 in `study/spots.rs`.
- Frequencies that add up to 1: 1e-9 (`preflop/nash/rnr`), 1e-4 (`gpu_multiway_plan/locks`, single precision), 1e-3 (`pio/walk`, another program's text).

## Checked

- 200 random spots by the programs before (e4a4a809) and after, one machine, release builds: 120 of two players (turn and river; four chip units, three storages, live caps, ICM, rake) and
  80 of three and four players. 920 answers (the solve; node, WHY, study and quiz at the root of the 2-way ones), compared as JSON without times and memory: all the
  same. Of them 12 WHY calls were refused, alike in both (storages that cannot be locked).
- Pinned trees and goldens unchanged.
- Time, medians of 5, old and new alternating, 4 threads, 4 cores, f32, no ante (dead money): turn KcQd7h4s, pot 100, stack 400, 1,500 iterations: 5.05 to 4.98 s; flop Kh7d2c, pot 60, stack 300,
  60 iterations: 13.74 to 13.79 s (spread 13.1 to 14.0): no difference.
