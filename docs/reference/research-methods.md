# Research methods

Solving methods that are built in and tested, and that nothing offers: no menu of the app, no schema and no `--help` lists them, because none was better than
DCFR on real spots. They are usable by name as before, with the same answers: `cfr_variant` of `postflop_solve` (and in the `spot` of the operations that take
one), `algorithm` of `postflop_solve_multiway`. A spot or a file solved with one says its name, the app shows it, and it goes on with it.

What is offered: `auto`, `dcfr`, `dcfr-g3`, `dcfr-g4`, `dcfr+` in 2-way pots; `dcfr`, `dcfr-g3`, `dcfr-g4`, `cfr+`, `dcfr+`, `vanilla`, `mccfr` in pots with three or more players.

| Name | What it is | 2-way | 3+ players |
|---|---|---|---|
| `dcfr-pf` | postflop-solver's schedule of DCFR: alpha 1.5, beta 0.5, gamma 3 counted from the last power of 4 (the strategy sums start again at iterations 4, 16, 64, 256, ...) | yes | yes |
| `linear` | linear CFR | yes | yes |
| `pcfr+` | predictive CFR+ (Farina, Kroer & Sandholm 2021) | yes | yes |
| `pdcfr+` | predictive DCFR+ (alpha 2.3, gamma 5) | yes | no |
| `sapcfr+` | predictive CFR+ with an asymmetric step on the prediction, fixed at 1/3 (Meng et al. 2025, arXiv 2503.12770) | yes | yes |
| `apcfr+` | the same with a step that adapts per information set | yes | yes |
| `apdcfr+` | the same paper's DCFR form | yes | yes |
| `sapdcfr+` | theta's `pdcfr+` with the 1/3 step | yes | no |
| `iro-prm+` | scale-invariant predictive regret matching, whose last iterate converges (arXiv 2611.36410) | yes | no |

`ireg-prm+` (the same with an extra-gradient prediction) is in the engine only: it does not converge on turns, and `postflop_solve` refuses it.

## What was measured, 2-way

Tables: `results/kernel_2026-12-14.md`, and experiments E2 and E3 in `results/experiments_2026-12-14.md`. DCFR (alpha 1.5, beta 0, gamma 2) was the fastest to
every target across river, turn and flop spots when deep targets count.

- To 0.3 % of the pot DCFR needs 60 / 120 / 130 iterations (river / turn / small flop), `pcfr+` 145 / 280 / 280, `sapcfr+` 95 / 195 / 180.
- `dcfr-pf` needs 8-12 % fewer iterations to 0.3-0.5 % of the pot, but more below 0.1 % (a turn to 0.05 %: 375 against 320), and it can stall on tiny spots
  (never 0.01 % on the polarised river toy).
- `linear` is no better than DCFR (nor is `dcfr+`, which is offered as it needs no strategy sums; about equal at 0.05 %).
- `pcfr+` and `pdcfr+` need about twice the iterations on every real spot. They are excellent only on tiny toys (polarised river: 25 against 2615 iterations to 0.01 %).
- `sapcfr+`, `apcfr+`, `apdcfr+`, `sapdcfr+` need 30-40 % fewer iterations than `pcfr+` / `pdcfr+`, but still more than `dcfr` on every real spot of the suite
  (river, turn, flop, ICM river and turn), and more memory: one more f32 per regret, two per hand for the adaptive ones. They win only on tiny spots at very deep targets.
- `iro-prm+` converges in its last iterate on small spots and is slower per iteration and overall everywhere else.

## What was measured, three players

Tables: `results/multiway_2026-12-14.md`, `results/experiments_2026-12-14.md` (E2), `results/engine2_2026-12-14.md`.

- On the tiny 3-way test spot (3 hand classes each) after 4000 iterations the largest gain was DCFR 1.17 %, CFR+ 1.24 %, `pcfr+` 1.67 %, `linear` 6.3 %, vanilla CFR 4.8 % of the pot;
  on the river benchmark after 250 iterations DCFR 0.29 %, `pcfr+` 0.57 %.
- Iterations to 0.3 % on the river benchmark: DCFR 200, `dcfr+` 225, `sapcfr+` 300, `apcfr+` 300, `apdcfr+` never (it stalls at 2.7 %).
- `dcfr-pf` needs about 25 % fewer iterations on turn_srp3 (largest gain 0.90 % against 1.16 % of the pot at 120 iterations; river_srp3 0.47 % against 0.63 % at 150, equal at 250), but on
  the 2-way river toy of the tests it stalls at 0.66 % of the pot where DCFR reaches 0.015 %.

## With other settings

- **Pruning** (`prune`): never with `linear`, which converges far more slowly with it, and nothing to skip with `iro-prm+`; the answer says so where the call asked for it
  ([why](solver.md#linear-averaging-runs-without-pruning-2026-12-28)). Linear CFR keeps negative regrets, a skipped action's stands still between revisits, and small rivers were still
  0.3-6 % of the pot from equilibrium after 3000 iterations (`results/reference_fuzz_2026-12-23`).
- **`low_memory` and `storage: "compact"`** need a method that keeps regrets at or above zero: `dcfr+` (the default there), or `pcfr+`, `pdcfr+`, `sapcfr+`, `apcfr+`, `apdcfr+`, `sapdcfr+`,
  `iro-prm+`. `dcfr-pf` and `linear` are refused with them.
- **GPU:** 2-way solves with these run on the CPU, and `run.device_note` says so. 3-way, the Metal kernel takes `dcfr-pf` and `linear`; the others run on the CPU.
- **Saves:** an exact save of a predictive method also holds what the method keeps between iterations (solver.md, theta-format.md).
- **theta-check:** `THETA_CHECK_VARIANT` takes every name.
