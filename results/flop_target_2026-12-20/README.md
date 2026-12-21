# Flop accuracy target: 0.05 % of the pot (2026-12-20; measured as 0.22 %, branch theta-flop-target)

**Decision, later the same day** (Kevin: "for flops i think we do 0.05%"): the flop default is **0.05 %** of the pot,
not the 0.22 % measured below. The table shows why: at 0.22 % the K72 BB root is still 41.5 points off the converged
answer; it needs about 0.05 % to settle (about 1,300 iterations, roughly 9x the 0.5 % time). Turns and rivers stay
0.5 %, Fast mode 1.5 %. With it the default `max_iterations` went from 1000 on every street to **2000 on a flop and
1200 on a turn or river** (Kevin: "2000 iteration cap for flop, turns and rivers at 1200"), so K72's ~1,300 fit under
the cap. The measurements below are of the 0.22 % version and were not rerun at 0.05 %.

## As measured: 0.22 %

Kevin (2026-12-20): "lets go for more accuracy then, like 0.22% target", after results/sims_settled_2026-12-20
showed the 40bb SRP K72r flop's BB root checking 44 % at the 0.5 % default and 94 % at 0.03 %.

**Ante structure.** GTO Wizard library structure, **0.125bb ante from every player, from the stack** (40.125bb
stacks, 1bb dead in the pot); BTN opens 2.3bb, BB calls (SRP: pot 6.1, 37.7 behind) or 3-bets to 9.2bb (3BP); ranges
and bet sizes of the built-in pack `mtt-40bb` (fixtures/gtow/preflop_lib_8max_40bb_regular_ante.json).

## What changed

- theta-study `mode.rs`: `FLOP_ACCURACY_PCT = 0.22`, `default_accuracy_pct(cards)` (0.22 on a flop, 0.5 =
  `HOME_ACCURACY_PCT` on a turn or a river), `board_cards`. `postflop_solve` in Default mode, and Exact (the
  continuation of a Fast solve), use it when the call gives no `accuracy`. Fast mode (1.5 %) is unchanged.
- **Only flops**: the code had one shared default (0.5 for every street), so it is now per street. Turns and rivers
  keep 0.5: at 0.5 % their first decisions were already within 1-2 points of the 0.03 % answer on the turn spots
  of sims_settled (the river 10 points; not part of this change).
- Not changed: re-solves, locks and the trust game keep their server default of 0.5 when called without `accuracy`
  (the app sends the form's value, below); the settled stop's floor stays 0.5 % (`settle::EARLY_FLOOR_PCT`). In
  these runs the early stop never ended a 0.22 % solve before its target.
- The app (postflop page, Sims): "% of pot" is blank by default and means the street's default; the placeholder
  shows it for the board (0.22 / 0.5), the tooltip says the rule. A form saved with the old 0.5 becomes blank once.
  Every solve, Exact, re-solve and lock from the page sends that value (`defaultAccuracyPct` in `js/simsmodel.js`,
  tested in `tests/sims_model.mjs`).
- Docs: USAGE.md (Stopping, "Fast mode and Default mode"), GUI.md, the `accuracy` schema text and the CLI's
  `--accuracy` help (goldens regenerated).

## Measurement

`crates/theta-api/examples/flop_target_eval.rs` (release, CPU, no GPU feature), `THETA_TUNE=off`,
`THETA_CACHE=off`, **6 solver threads under `nice -n 20`** (Kevin was playing on this Mac; load average 40-60 from
other work, 11:06-11:53 and a second pass at about 12:00; not under `scripts/bench.sh lock`). Each flop solved as the
app's Sims solves it (`postflop_solve`, `settle: "early"`) to 0.5 % and 0.22 %, and to 0.03 % without the settled
check as the reference. Nodes: the root (BB) and BTN's first decision after a check. `max pp`: the largest
action-frequency difference from the reference (points of the range); `range differs`: the share of the range
playing a different strategy (half the L1 distance per hand, weighted by the hand's weight). Iterations and
strategies are exact (the solve gives the same answer on any thread count); the times are indicative only.

| flop | target | iterations | s | exploitability | root: BB check | root max pp vs 0.03 % | root range differs | BTN after check max pp |
|---|---|---|---|---|---|---|---|---|
| SRP Ks7d2c | 0.5 % | 150 | 131 | 0.484 % | 43.1 % | 50.4 | 50.4 % | 0.7 |
| SRP Ks7d2c | **0.22 %** | 333 | 343 | 0.200 % | 52.0 % | **41.5** | 41.5 % | 0.1 |
| SRP Ks7d2c | 0.03 % (ref) | 1633 | 1259 | 0.028 % | 93.5 % | - | - | - |
| SRP Th9h6c | 0.5 % | 150 | 129 | 0.398 % | 78.7 % | 17.6 | 17.6 % | 4.0 |
| SRP Th9h6c | **0.22 %** | 233 | 203 | 0.204 % | 85.6 % | **10.6** | 10.6 % | 2.5 |
| SRP Th9h6c | 0.03 % (ref) | 733 | 458 | 0.030 % | 96.3 % | - | - | - |
| SRP 8d8c3h | 0.5 % | 120 | 49 | 0.453 % | 51.0 % | 2.0 | 4.3 % | 0.3 |
| SRP 8d8c3h | **0.22 %** | 187 | 71 | 0.217 % | 50.9 % | **2.1** | 3.0 % | 0.1 |
| SRP 8d8c3h | 0.03 % (ref) | 733 | 236 | 0.030 % | 53.0 % | - | - | - |
| 3BP Ah9d4c | 0.5 % | 62 | 12 | 0.305 % | 1.5 % | 1.4 | 1.4 % | 0.3 |
| 3BP Ah9d4c | **0.22 %** | 77 | 16 | 0.184 % | 0.8 % | **0.7** | 0.7 % | 0.2 |
| 3BP Ah9d4c | 0.03 % (ref) | 187 | 35 | 0.029 % | 0.1 % | - | - | - |

Reading:
- **Cost**: 0.22 % takes 1.2-2.2x the iterations of 0.5 % (K72 2.2x, T96 1.55x, 883 1.56x, A94 1.24x) and
  1.2-2.6x the time in these loaded runs (K72 131 -> 343 s, T96 129 -> 203 s, 883 49 -> 71 s, A94 12 -> 16 s).
- **Gain**: the root gets closer to the converged answer where it was far: T96 17.6 -> 10.6 points, A94 1.4 -> 0.7.
  Where 0.5 % was already close (883, 2 points) nothing changes.
- **K72 stays far**: at 0.22 % the BB root still checks 52 % against 93.5 % (41.5 points off; 50.4 at 0.5 %).
  This root is close to indifferent between check and the small bet, so its frequencies drift slowly while
  exploitability is already low. From sims_settled's trace of the same spot: 39.9 points at 0.2 %, 23.2 at 0.1 %,
  5.4 at 0.05 %. A target that fixes K72 would be about 0.05 % (about 1300 iterations, roughly 9x the 0.5 %
  time). The amber **Target** label (sims_settled) still flags such answers.
- The early (settled) stop with its 0.5 % floor did not end any 0.22 % solve before the target. In the first pass,
  where the 0.03 % runs also had the check on, it ended the 8d8c3h run at 0.217 % (187 iterations) and the Ah9d4c
  run at 0.045 % (150) with the root within 2 points; those runs were redone without the check for the reference
  (`measure_pass1.json` / `measure_pass2.json`).

## Files

`spots.sn` (the spots; `spots.json` is its output with `threads: 6` added), `measure.json` (both passes, the
reference without the check), `measure_pass1.json`, `measure_pass2.json`, `measure.log`, `run.uptime`. Command:
`nice -n 20 target/release/examples/flop_target_eval spots.json measure.json 0.5,0.22,0.03`.
