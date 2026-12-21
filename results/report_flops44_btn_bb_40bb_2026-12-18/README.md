# Flop report, 44 flops: 40bb BTN vs BB single-raised pot (2026-12-18)

`postflop_report` on `flops44` (44 flops weighted to stand for all 22,100), run for the Theta Poker redesign's flop
report. **Not used:** at these settings the root frequencies had not settled (below).

## Settings

- Spot: GTO Wizard library spot MTTGeneral, 8-max, 40.125bb, **ante 0.125bb from each player, from the stack**
  (1bb dead), BTN opens 2bb, BB calls. Flop pot 6.1bb (610 chips, 1bb = 100), 37.7bb behind.
- Ranges: the flop-root ranges of the theta fixture `fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json` (BB =
  OOP, BTN = IP). They come from the Ks7d2c board, so combos holding Ks, 7d or 2c are 0 on every flop (about 11% of
  the combos, the same for both players).
- Tree (`req.js`): flop BB b33 + check (lead), BTN b20 / b33 / b75 after a check, raises all-in only; turn and river
  b75 + all-in; cap 3; all-in commit 0.65.
- `accuracy` 1.5 (% of the pot), `max_iterations` 300, 6 threads, chip EV, no rake.
- Machine: M3 Pro under full load (merge gates and a speed pass ran at the same time, the report at nice 10):
  5,428 s wall, 2.8 GB peak.
- Files: `req.js` (builds `req.json`), `req.json`, `report.json` (the whole answer), `report.log` (stderr).

## What came out

Every flop stopped at 62 to 120 iterations with exploitability 0.91 to 1.49% of the pot, and the root strategies are
still close to the uniform start:

| | theta, 44 flops (weighted) | GTO Wizard library, 6 flops of the same spot |
|---|---|---|
| BB first: check | 47.4% (26.5 to 68.6% by flop) | 100% on Ks7d2c, Ah9d4c, Qs8s3s, QsQd5c; 99.6% Th9h6c; 53.3% 6d5c4h |
| BB first: lead b33 | 52.5% | 0% on four of six; 0.4% Th9h6c; 46.7% 6d5c4h |
| BTN after the check: check | 3.4% (0.1 to 18.3%) | 9.0% Ks7d2c, 0% Ah9d4c, 29.6% Qs8s3s, 0.2% QsQd5c, 46.5% Th9h6c, 52.2% 6d5c4h |
| BTN after the check: b20 / b33 / b75 | 41.0 / 38.0 / 17.5% | (GTO Wizard's tree has b20 / b33 / b55 / b83 / b125) |

The two trees differ (GTO Wizard's has more BTN sizes) and the flop sets differ, but no tree difference turns
"BB checks 100%" into "BB leads half the time" on every texture. The near 50/50 BB split and the near-even split of
BTN's three sizes are what a solve looks like before its root regrets have separated: the actions' values are close,
so a loose accuracy target (1.5% of the pot) is met long before the frequencies mean anything.

## Follow-up

- A quick report should check that its root frequencies have settled (for example, the root strategy's change over
  the last iterations, or each root action's regret relative to the pot) and keep solving, or flag the flop, instead
  of stopping at the exploitability target alone. Same family as the low-memory spike guard and the Play review that
  graded decisions against a solve with almost no iterations.
- Re-run with `accuracy` 0.3 (or the settled-root check) before using theta's flop reports in the GUI.
