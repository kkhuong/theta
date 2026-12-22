# The settled stop for Sims solves (2026-12-20, slot d, branch theta-sims-settled)

The task was to turn on the settled check (pending item "Turn on the settled check for Sims solves") so that the
app's Sims solves stop once the strategy stops changing in a way that matters, not only when they reach an
exploitability number. They must never stop below a minimum accuracy the UI shows. The status says **Settled** or
**Target**.

**Ante structure.** 40bb spots: GTO Wizard library structure, **0.125bb ante from every player, from the stack**
(40.125bb stacks, 1bb dead in the pot); BTN opens 2.3bb, BB calls (SRP) or 3-bets to 9.2bb (3BP); ranges per hand
class from `fixtures/gtow/preflop_lib_8max_40bb_regular_ante.json` (the built-in pack `mtt-40bb`). `toy_turn`: no
ante, pot 100 of dead money. `big_menu` (100bb): no ante, pot 6bb. Preflop reference spot (not changed, see
below): 8-max MTT ICM, **BB ante 1bb posted after the blind, from the stack**.

## What existed

- theta-postflop `settle` (results/settled_root_2026-12-18) tracks the range-weighted frequencies of the root and of
  IP's first decision after a check at every exploitability check. A solve is *settled* once each frequency has
  stayed within 5 points over the last half of the solve (at least 100 iterations). The policy was **require**:
  `settle: true` stops at the target only once the solve is also settled. Otherwise the solve goes on to its cap
  and is flagged `settle_warning`. Reports and Play use it; `postflop_solve` has it off.
- Sims solves (the app's postflop page: `postflop_solve` with the form's accuracy, 0.5 % of the pot by default, or
  Fast mode's 1.5 % / 60 s) ran without the check. The Sims turn and river reports said "Not checked".

## What changed

- **The early policy** (`settle: "early"`, theta-postflop `SettleConfig { early, floor_pct }`,
  `Settle::stop_early`, `Settle::may_stop_at_target`). There is one stop rule: the solve stops at its target as
  without the check, **or** at the first check where both of these hold:
  1. The street's first decisions are settled: the root, IP's first decision after a check, and every decision one
     step after those (the answers to the first bets and raises; at most 12). Every action's share of the range
     moved at most **2 points** (`EARLY_BAND_PP`) over the last half of the solve, after at least 100 iterations,
     and the check is not a spike.
  2. Exploitability is at most the **floor, 0.5 % of the pot** (`EARLY_FLOOR_PCT`, Default mode's target). This is
     the minimum accuracy an early stop always has. A floor at or under the target never stops a solve early.

  `run.stopped_by` is now `"settled"` / `"target"` / a limit. `run.settle` adds `early`, `floor_pct` and
  `stopped_early`. `accuracy.stopped_by` follows it, and the text gains "(settled before the target X %)". A solve
  that reaches its target unsettled stops there without a flag. Its `run.settle.movement_pp` says how much it
  still moved. A solve that stops at a limit unsettled is flagged as before.
- **The app**: every postflop solve from the app sends `settle: "early"`. Exact, locks and re-solves keep the
  spot's `settle`. The accuracy line and the Sims spot card show a short label: **Settled** (green/accent) or
  **Target**. **Target** turns amber when the first decisions still moved more than the band at the target. The
  numbers are in the tooltip only, e.g. "Moved 0.2 pts · Band 2 pts · 0.09% of the pot · Floor 0.5% · Target 0.05%
  · 187 it". The logic is `stopLabel` in `js/simsmodel.js`.
- **Preflop: not changed.** The enumerated engine runs a fixed 150 (Fast) or 300 (Default) iterations: 1.9 s and
  3.8 s on the 8-max MTT ICM spot (results/break_mode_2026-12-17). An early stop could save at most a few seconds
  there. Monte Carlo already stops at its own confidence-interval target. Neither is worth a second stop rule.

## Calibration (iterations; `traces/`, `calibrate.sn`, `calibration.json`)

`trace.sn` solved each spot to 0.03 % of the pot (at most 2000 iterations), recording at every check the
frequencies of every decision the early policy tracks (floor set so it never fires). `big_menu` was stopped after 17 minutes to keep the night window for timings. It is covered by the
measurement below at 0.5 %. `calibrate.sn` replays a rule
with the code's window. For each target it reports where the full solve stops, where the early stop would stop, and
the largest frequency difference over the tracked decisions between them. It also reports the full-target answer
against the long (0.03 %) answer. Rule below: band 2 points, floor 0.5 %. Bands 3 and 5 were also tried. Band 5
stops `srp_k72r` at 150 iterations, **14-29 points** away from the full-target answer at 0.1-0.2 %. Band 3 behaves
like band 2 except on the 3-bet flop and the turn at 0.05-0.1 %.

| spot | target % | full solve: it | early stop: it | saved | early vs full (pp) | full vs long (pp) |
|---|---|---|---|---|---|---|
| 3bp_a94r | 0.5 | 62 | - | 0 % | 0.00 | 1.47 |
| 3bp_a94r | 0.3 | 77 | - | 0 % | 0.00 | 1.05 |
| 3bp_a94r | 0.2 | 77 | - | 0 % | 0.00 | 1.05 |
| 3bp_a94r | 0.1 | 120 | - | 0 % | 0.00 | 0.44 |
| 3bp_a94r | 0.05 | 150 | - | 0 % | 0.00 | 0.21 |
| river_k72r49 | 0.5 | 62 | - | 0 % | 0.00 | 9.94 |
| river_k72r49 | 0.3 | 96 | - | 0 % | 0.00 | 4.55 |
| river_k72r49 | 0.2 | 120 | - | 0 % | 0.00 | 3.16 |
| river_k72r49 | 0.1 | 150 | - | 0 % | 0.00 | 2.22 |
| river_k72r49 | 0.05 | 233 | - | 0 % | 0.00 | 0.42 |
| srp_k72r | 0.5 | 150 | - | 0 % | 0.00 | 50.42 |
| srp_k72r | 0.3 | 233 | - | 0 % | 0.00 | 46.74 |
| srp_k72r | 0.2 | 383 | - | 0 % | 0.00 | 39.85 |
| srp_k72r | 0.1 | 833 | - | 0 % | 0.00 | 23.20 |
| srp_k72r | 0.05 | 1333 | - | 0 % | 0.00 | 5.44 |
| toy_turn | 0.5 | 50 | - | 0 % | 0.00 | 1.66 |
| toy_turn | 0.3 | 62 | - | 0 % | 0.00 | 1.74 |
| toy_turn | 0.2 | 77 | - | 0 % | 0.00 | 1.42 |
| toy_turn | 0.1 | 96 | - | 0 % | 0.00 | 1.08 |
| toy_turn | 0.05 | 150 | 120 | 20 % | 0.52 | 0.33 |
| turn_k72r4 | 0.5 | 77 | - | 0 % | 0.00 | 1.06 |
| turn_k72r4 | 0.3 | 96 | - | 0 % | 0.00 | 0.91 |
| turn_k72r4 | 0.2 | 120 | - | 0 % | 0.00 | 0.81 |
| turn_k72r4 | 0.1 | 187 | - | 0 % | 0.00 | 0.49 |
| turn_k72r4 | 0.05 | 283 | 187 | 34 % | 0.23 | 0.26 |

What the traces show:
- **At the app's default target (0.5 %) and down to 0.2 %, the target always comes first** on every spot. At that
  point the first decisions are still moving far more than 2 points over the last half of the solve, so a safe
  early stop never fires. A band loose enough to fire there (5 points) stops at frequencies 6-29 points away from
  the full solve. That would be a misleading strategy, so it is rejected.
- **The early stop pays only on strict targets**: 20 % (toy turn) and 34 % (K72 turn) fewer iterations at 0.05 %,
  within 0.23-0.52 points of the full-target answer at the tracked nodes.
- **The full target itself can be far from converged** at the nodes Sims shows: on the SRP K72r flop (jam-only
  raise tree) the 0.5 % answer is **50 points** away from the 0.03 % answer at the root (BB checks 44 % at 187
  iterations, 94 % at 1633), and the river is 10 points away. This is the problem the require policy fixes for
  reports. For Sims solves the amber **Target** label now shows it ("Moved N pts" in the tooltip) without changing
  the solve.

## Measurement (wall time, quiet machine; `measure.sh`, `measure.json`)

Settings: release build of this branch (`sims_settled_eval`, fat LTO, CPU only: this build has no GPU feature, the
same for both sides), every core, `THETA_TUNE=off`, `THETA_CACHE=off`, run under `scripts/bench.sh lock --quiet`
(quiet at 03:42, load 2.7; finished 04:02). For each spot and target the example runs `postflop_solve` without
the check (the full target, as Sims solved before) and with `settle: "early"` (as Sims solves now) on the same
arguments. Small spots: 3 repeats per side, alternating, median. `srp_k72r` and `big_menu`: 1 repeat. It then
reads from both answers the decisions the early check tracks, plus a **control** node it does not track: the next
street's first decision after check-check on its first card. Columns: wall seconds (iterations); `saved` = 1 -
early / full wall time; `max pp` = largest action-frequency difference over the tracked decisions (percentage
points); `max action EV` = largest difference in an action's EV (chips, actions at 1 % or more, conditional on the
hands that take it); game value difference in chips (the 40bb spots' chips are big blinds; the toy's pot is 100).

| spot | target % | full: s (it) | early: s (it) | stopped by | saved | max pp (tracked) | max action EV | game value diff (OOP / IP) | control node pp |
|---|---|---|---|---|---|---|---|---|---|
| toy_turn | 0.5 | 0.02 (50) | 0.03 (50) | target | -2 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| toy_turn | 0.2 | 0.03 (77) | 0.03 (77) | target | -4 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| toy_turn | 0.1 | 0.03 (96) | 0.03 (96) | target | -3 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| toy_turn | 0.05 | 0.05 (150) | 0.04 (120) | settled | 21 % | 0.52 | 2.651 | -0.001 / +0.001 | 1.03 |
| 3bp_a94r | 0.5 | 5.82 (62) | 5.83 (62) | target | -0 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| 3bp_a94r | 0.2 | 6.96 (77) | 6.97 (77) | target | -0 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| 3bp_a94r | 0.1 | 10.21 (120) | 10.22 (120) | target | -0 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| 3bp_a94r | 0.05 | 12.21 (150) | 12.24 (150) | target | -0 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| turn_k72r4 | 0.5 | 0.20 (77) | 0.20 (77) | target | -1 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| turn_k72r4 | 0.2 | 0.29 (120) | 0.29 (120) | target | 0 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| turn_k72r4 | 0.1 | 0.42 (187) | 0.43 (187) | target | -1 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| turn_k72r4 | 0.05 | 0.62 (283) | 0.44 (187) | settled | 29 % | 0.23 | 2.062 | -0.000 / +0.000 | 0.17 |
| river_k72r49 | 0.5 | 0.01 (62) | 0.01 (62) | target | -13 % | 0.00 | 0.000 | +0.000 / +0.000 | - |
| river_k72r49 | 0.2 | 0.02 (120) | 0.02 (120) | target | -10 % | 0.00 | 0.000 | +0.000 / +0.000 | - |
| river_k72r49 | 0.1 | 0.02 (150) | 0.02 (150) | target | -11 % | 0.00 | 0.000 | +0.000 / +0.000 | - |
| river_k72r49 | 0.05 | 0.03 (233) | 0.03 (233) | target | -10 % | 0.00 | 0.000 | +0.000 / +0.000 | - |
| srp_k72r | 0.5 | 50.22 (150) | 46.39 (150) | target | 8 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| srp_k72r | 0.1 | 224.09 (833) | 226.33 (833) | target | -1 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |
| big_menu | 0.5 | 167.48 (433) | 168.05 (433) | target | -0 % | 0.00 | 0.000 | +0.000 / +0.000 | 0.00 |

Reading:
- **Time saved at the app's default (0.5 %) and at 0.2-0.1 %: none.** Every spot stops at its target on the same
  iteration as before, with an identical answer (0.00 points, 0.000 EV everywhere). The early stop never fired.
  The check costs nothing measurable: reading up to 12 decisions per check is within run-to-run noise (3BP flop
  5.82 vs 5.83 s; SRP flop 0.1 % 224 vs 226 s; 100bb big menu 167.5 vs 168.1 s). The SRP flop 0.5 % pair
  (50.2 vs 46.4 s, one repeat each) is noise on an identical 150-iteration solve. The river solves take 10-30 ms,
  so a few milliseconds of reading shows as -10 %.
- **Time saved at a strict target (0.05 %): 21 % on the toy turn, 29 % on the K72 turn** (0.62 -> 0.44 s, 283 ->
  187 iterations). The 3BP flop and the river reached 0.05 % first.
- **Accuracy cost where it stopped early:** at most **0.52 points** of frequency at the tracked decisions, game
  values within **0.001 chips**, the untracked control node within 1.03 points (toy) and 0.17 points (K72 turn).
  The largest action-EV gaps (2.7 chips toy, 2.1 bb K72 turn) are raises taken 8-9 % of the time after a bet.
  Their EV is an average over the few hands that raise, and it moves as that set moves by a fraction of a point.
  The game values show the strategy is the same.
- So the settled stop is safe (it never shows a strategy more than about half a point from the full solve, and it
  is never below Default accuracy). At the accuracies Sims uses by default its benefit is zero. The useful part for
  Sims at 0.5 % is the status: the amber **Target** label marks answers whose first decisions are still moving
  (the SRP K72r root moves 50 points between 0.5 % and 0.03 %).


## Tests

- theta-postflop `settle::tests::the_early_stop_and_its_floor`: the stop rule (settled under the floor stops,
  above the floor does not, a move out of the band ends it), the floor's validation, the require policy and the
  check off never stop early, and the defaults.
- theta-study `settle::tests::arguments`: `"early"`, `{early, floor_pct}`, `floor_pct` only with `early`.
- theta-api `tests/settled_root.rs::the_early_stop`: the toy at 0.02 % stops settled before the target, under
  the floor, with `stopped_by` and `accuracy` saying so. The checks up to the stop match the full solve. A floor
  nothing reaches gives the full solve exactly. A target at or above the floor is the solve without the check
  (checks and game values identical).
- theta-server `tests/sims_model.mjs`: `stopLabel`, i.e. Settled / Target / amber Target, the tooltips, and no
  label on a limit, a cancel or an opened tree.

## Files

`spots.sn` (the spots; `snake spots.sn OUT.json [ids]` writes them for the example), `trace.sn`, `traces/`,
`calibrate.sn`, `calibration.json`, `measure.sh`, `measure.json`, `table.sn` (the tables above). The example is
`crates/theta-api/examples/sims_settled_eval.rs`.
