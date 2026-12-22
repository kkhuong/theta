# VAD-CFR (volatility-adaptive discounted CFR): tested, no gain, 2026-12-21

We tried VAD-CFR from "Discovering Multiagent Learning Algorithms with Large Language Models" (Li,
Schultz, Hennes, Lanctot, arXiv 2602.16928v2): does it reach the same accuracy in less time than Theta's DCFR on real
poker spots? The comparison is iterations (CPU time was not measured) to the same exploitability target (0.3 / 0.1 / 0.05 % of the
pot; 2 % on the leaf-net label spots). Exploitability is always an exact, unpruned best response, checked every 5
iterations.

**The code is not in Theta.** With no gain, one more option would only be one more thing to test in every combination. It is
archived on the branch `theta-vad-cfr` at commit `c38d9b5` of our development repository (not in the public mirror). There
it is `cfr_variant: "vad-cfr"` in `postflop_solve` and `kernel::VadParams` in theta-postflop. File, test and option names
below refer to that commit.

## Verdict

**On iterations to target, VAD-CFR is not worth switching to.** Flop counts are still pending and CPU time per iteration was not measured, so
this is a verdict on the river, the turn and the leaf-net label spots, and on iterations only.

- **The paper's constants: far worse than DCFR on every real spot.** The average starts at iteration 500, so no target is
  met before iteration 501, where DCFR needs 60-165 iterations to 0.3 % of the pot and 165-445 to 0.05 %. On `icm_turn` it
  had not reached 0.05 % after 1,500 iterations.
- **Tuned within the paper's own hyperparameters (optimism 0, warm-up 50): about DCFR.** Over the six river and turn spots it
  needs 0.93x DCFR's iterations to 0.3 % and 0.1 %, and 0.99x to 0.05 % (geometric means); at 0.05 % it is ahead on three
  spots and behind on three. The setting was chosen on these same spots, so the edge is flattering. DCFR+, which Theta
  already has, gets 0.96x / 0.97x / 0.98x.
- **Leaf-net label spots: the tuned setting loses** (55 and 55 iterations to 2 %, DCFR 50 and 40). Its warm-up of 50 rules
  out any earlier hit, and a warm-up of 25 was not run there.
- **The volatility adaptation, the paper's main idea, adds almost nothing** on the two spots where it was switched off.
- **No single setting wins across the spot classes.** The default stays DCFR, and the iteration counts give no reason to write a
  vector kernel for VAD-CFR.

## The update rules as implemented

The paper gives the algorithm as code: Listing 3 (a summary) and **Listing 5** (the full program, appendix 7.1).
Where they disagree, Listing 5 is what was run, and it is what Theta follows (Listing 3 adds the optimism as a constant
to every regret; Listing 5 multiplies the boosted last regret by it. Listing 3's strategy uses the instantaneous
magnitude for the volatility; Listing 5 uses the EWMA). Text checked against the arXiv HTML of v2, 2026-12-21.

Per infoset (a decision and a hand). `t` = the 1-based iteration (the paper's `iteration_number + 1`), `r_t(a)` the
instantaneous counterfactual regret, `R` the accumulated regret, `sigma` the played strategy, `u` the regret unit
(below):

| step | rule (paper's constants) |
|---|---|
| magnitude | `m_t = max_a abs(r_t(a)) / u` |
| volatility | `E_t = m_t` if `t = 1`, else `0.1 m_t + 0.9 E_{t-1}`; `v_t = min(1, E_t / 2)` |
| discounts | `alpha = max(0.1, 1.5 - 0.5 v_t)`, `beta = min(alpha, -0.1 - 0.5 v_t)`; `d+ = t^alpha / (t^alpha + 1)`, `d- = t^beta / (t^beta + 1)` |
| boost | `b_t(a) = 1.1 r_t(a)` if `r_t(a) > 0`, else `r_t(a)` |
| regret | `R_t(a) = max(-20 u, d(R_{t-1}(a)) R_{t-1}(a) + b_t(a))`, `d(x) = d+` if `x >= 0` else `d-` (no clipping at 0) |
| next strategy | `q(a) = d(R_t(a)) R_t(a) + w_t b_t(a)`, `w_t = max(0, 1 - 0.5 v_t) / (1 + (t-1)/100)`; `sigma_{t+1} ~ max(0, q)^1.5`, uniform if no `q > 0` |
| average | only for `t > 500`: `S += w reach sigma_t`, `w = t^gamma x 1/(1 + m_t^1.5) x max(0.1, sqrt(1 + m_t/2))`, `gamma = min(4, 2 + 1.5 min(1, m_t/2))` (this iteration's magnitude, not the EWMA); `reach` = the player's own reach |

Points where the paper leaves a choice, and what Theta does:

- **EWMA state.** Listing 5 keeps one scalar in the accumulator object and updates it at every infoset visit, so in the
  paper's sequential traversal it is a mix over the last ~10 infosets visited, in visiting order. Theta keeps it per
  infoset: a traversal-order scalar would depend on thread scheduling (no reproducible bits), and per infoset is what
  the paper's text describes. The strategy class has its own copy of the same EWMA fed the same values, so one state
  serves both.
- **Regret unit `u`.** The paper's games pay about one unit, and its constants (2 for the largest expected regret, -20
  for the floor) are in those units. Theta's regrets are chips (or utility) times the opponent's reach mass, so `u` =
  the pot's value to the player (chips: the pot; with a payoff table: winning minus losing the pot) x the opponent's
  mean starting reach mass per hand. The sweep over `max_inst_regret` covers other scales.
- **Order.** Alternating updates (player 0 then 1), as every Theta variant; the strategy at a node is computed when it
  is walked, from the regrets and the iteration of its last update, which is the paper's "after the regret update".
- **Averaging storage.** `S` is kept scaled by `t^-4` (`S <- S ((t-1)/t)^4 + (w / t^4) reach sigma`): the same average
  after normalisation, in f32 range.
- `t^e` is `e^(e ln t)` with a small exponential of our own in basic IEEE operations (`vad_exp`: the same bits on every
  OS, checked against libm to 1e-14).

**Memory.** Beside the tree: one f32 per regret entry (the boosted last regret; none when the optimism is 0) and one f32
per hand of each decision (the EWMA). With f32 storage that is about 1.7x DCFR's regrets + sums with optimism, about
1.2x without. **16-bit storage** (`compressed`) works: regrets and sums are packed, the extra state stays f32
(test `vad_cfr_on_compressed_storage`; the leaf-net spots below run on it). **Compact storage and `low_memory`** are
refused by `postflop_solve`: they keep no strategy sums and report the regret match of the regrets, while VAD-CFR's
answer is its weighted average (its regrets may be negative and its played strategy is a projection of them). The GPU
paths run DCFR+ only, as before. theta-multiway: not ported.

**Correctness.** The exact LP oracle (KK/65s vs QQ, `tests/oracle.rs`, every variant) passes with the paper's constants:
frequencies within 0.01, exploitability below 0.2 % of the pot after 3,000 iterations. On the polarised toy river every
check after iteration 500 is at or below 0.00001 % of the pot (`vad_cfr_converges_with_the_papers_constants`). Without the
warm-up it converges on the turn and its bits do not depend on the thread count
(`vad_cfr_without_warmup_converges_and_is_deterministic`).

## Spots

exp_bench's suite (`crates/theta-postflop/examples/exp_bench.rs`): `river_srp` Kh7d2c5s9h, `turn_srp` Kh7d2c5s (pot 1000,
stack 2000), `flop_small` Kh7d2c (stack 3500, bet 75 % + all-in); BB defend vs BTN open; bets 33/75 % + all-in, raises
all-in, cap 2. `icm_river`, `icm_turn`: the same boards as a 6-max final table (ICM 40/25/15/10/6/4 % of $100; BTN 25 bb
opens 2.5, BB 20 calls; **BB ante 1 bb posted by the BB on top of the blind**; gap = the larger player's gain over the
pot's $ value). `river_3bp`, `turn_3bp`, `flop_3bp` Ks9d4c(6h)(2s): SB 3-bets to 10.5 bb over a 2.5 bb BTN open, BTN
calls; 100 bb stacks, **no ante**; pot 2200 chips (1 bb = 100), 8950 behind. `river_polar`: KK,65s vs QQ, pot 100, stack
100, one pot bet (a toy). Leaf-net label spots: `leafnet_data`'s spots 0 and 1 (chip EV), realization's tree and 16-bit
storage, target 2 % (`crates/theta-api/examples/vad_leafnet.rs`).

Iteration counts are deterministic (the same for 1 and 4 threads); they were run on a busy Mac with 1-4 threads.

## Iterations to target

Iterations to 0.3 / 0.1 / 0.05 % of the pot (`>n`: not reached in n iterations). The fourth config is the tuned setting,
the last is the paper's.

| spot | `dcfr` | `dcfr+` | `pcfr+` | `vad-cfr{warmup=50;initial_optimism=0}` | `vad-cfr` |
|---|---|---|---|---|---|
| river_srp | 60 / 105 / 165 | 65 / 105 / 165 | 145 / 315 / 505 | 60 / 95 / 170 | 505 / 505 / 505 |
| turn_srp | 120 / 210 / 300 | 140 / 215 / 315 | 285 / 525 / 790 | 100 / 190 / 285 | 1015 / 1015 / 1135 |
| icm_river | 90 / 165 / 230 | 80 / 145 / 200 | 165 / 355 / 525 | 65 / 145 / 215 | 505 / 505 / 505 |
| icm_turn | 165 / 335 / 445 | 125 / 280 / 385 | 335 / 680 / 965 | 180 / 315 / 460 | 505 / 615 / >1500 |
| river_3bp | 85 / 170 / 270 | 85 / 195 / 305 | 175 / 435 / 735 | 85 / 160 / 255 | 505 / 505 / 575 |
| turn_3bp | 120 / 225 / 325 | 110 / 215 / 315 | 230 / 485 / 755 | 120 / 225 / 335 | 505 / 505 / 565 |
| river_polar | 105 / 280 / 530 | 50 / 115 / 205 | 20 / 25 / 30 | 60 / 70 / 125 | 505 / 505 / 505 |

- `river_polar` is a toy: there the tuned setting beats DCFR clearly and PCFR+ beats both. It does not carry over to the
  real spots, where PCFR+ needs 2.1-2.5x DCFR's iterations.
- **Flops: pending.** `flop_small` is still to be run (DCFR, DCFR+ and the tuned setting). `flop_3bp` was dropped, and the
  large K72 flop was left out for memory.

Leaf-net label spots, iterations to 2 % (checks every 5; `raw/leafnet.tsv`; the paper's warm-up of 500 was not run, as it
cannot hit before iteration 501):

| spot | `dcfr` | `dcfr+` | `pcfr+` | `vad-cfr{warmup=50;initial_optimism=0}` | `vad-cfr{warmup=0}` |
|---|---|---|---|---|---|
| 0: Kc9d5c, SPR 6.20 | 50 | 45 | 85 | 55 | 65 |
| 1: Jc7c6d, SPR 6.37 | 40 | 40 | 75 | 55 | 55 |

## The paper's hyperparameters

Geometric mean of iterations against DCFR over the six real river and turn spots:

| config | 0.3 % | 0.1 % | 0.05 % | spots at or below DCFR's count (0.05 %) |
|---|---|---|---|---|
| `dcfr+` | 0.96 | 0.97 | 0.98 | 4 of 6 |
| `dcfr` | 1.00 | 1.00 | 1.00 | 6 of 6 |
| `pcfr+` | 2.09 | 2.38 | 2.51 | 0 of 6 |
| `vad-cfr` | 5.59 | 3.09 | missed | 0 of 6 |
| `vad-cfr{warmup=0}` | 1.23 | 1.30 | 1.36 | 0 of 6 |
| `vad-cfr{warmup=0;initial_optimism=0}` | 0.96 | 0.96 | 1.00 | 3 of 6 |
| `vad-cfr{warmup=100;initial_optimism=0}` | 1.18 | 0.94 | 0.97 | 4 of 6 |
| `vad-cfr{warmup=25;initial_optimism=0}` | 0.95 | 0.96 | 1.01 | 3 of 6 |
| `vad-cfr{warmup=50;initial_optimism=0.3}` | 1.00 | 0.96 | 0.98 | 4 of 6 |
| `vad-cfr{warmup=50;initial_optimism=0}` | 0.93 | 0.93 | 0.99 | 3 of 6 |
| `vad-cfr{warmup=50;initial_optimism=0;base_beta=0.5}` | 1.14 | 1.15 | 1.26 | 0 of 6 |
| `vad-cfr{warmup=50;initial_optimism=0;boost=1.0}` | 0.97 | 0.93 | 0.98 | 5 of 6 |
| `vad-cfr{warmup=50;initial_optimism=0;max_inst_regret=20}` | 0.94 | 0.94 | 0.99 | 4 of 6 |

- Optimism costs iterations: without a warm-up, 1.23x / 1.30x / 1.36x with it and 0.96x / 0.96x / 1.00x without.
- `base_beta=0.5` (slower forgetting of negative regrets) is worse everywhere.
- The settings around the tuned one differ by a few percent, about one check interval, so their order means little.

One change at a time from the tuned setting, on two spots only (0.3 / 0.1 / 0.05 %):

| config (one change from the tuned setting) | river_srp | turn_srp |
|---|---|---|
| `vad-cfr{warmup=50;initial_optimism=0}` | 60 / 95 / 170 | 100 / 190 / 285 |
| `vad-cfr{warmup=50;initial_optimism=0;base_beta=0.5}` | 75 / 125 / 215 | 130 / 240 / 360 |
| `vad-cfr{warmup=50;initial_optimism=0;boost=1.0}` | 65 / 100 / 175 | 105 / 190 / 285 |
| `vad-cfr{warmup=50;initial_optimism=0;max_inst_regret=20}` | 60 / 100 / 175 | 105 / 190 / 275 |
| `vad-cfr{warmup=50;initial_optimism=0;base_alpha=2}` | 70 / 135 / 270 | 125 / 245 / 390 |
| `vad-cfr{warmup=50;initial_optimism=0;base_gamma=3}` | 60 / 95 / 170 | 100 / 180 / 275 |
| `vad-cfr{warmup=50;initial_optimism=0;ewma_decay=1.0}` | 60 / 95 / 165 | 100 / 185 / 285 |
| `vad-cfr{warmup=50;initial_optimism=0;gamma_sensitivity=0;stability_exponent=0;magnitude_exponent=0}` | 60 / 95 / 165 | 100 / 185 / 270 |
| `vad-cfr{warmup=50;initial_optimism=0;negative_cap=-2}` | 60 / 95 / 170 | 100 / 190 / 285 |
| `vad-cfr{warmup=50;initial_optimism=0;policy_exponent=1.0}` | 55 / 100 / 160 | 110 / 215 / 525 |
| `vad-cfr{warmup=50;initial_optimism=0;volatility_sensitivity=0}` | 65 / 100 / 185 | 105 / 195 / 290 |

`volatility_sensitivity=0` fixes the discounts, `ewma_decay=1.0` drops the smoothing, and the three-zero row makes the
averaging weights a plain `t^2`. Each lands within 15 iterations of the tuned setting at every target. The plain average is
slightly faster. `base_alpha=2`, and at 0.05 % on the turn `policy_exponent=1.0`, are clearly worse.

## CPU time

**Not measured.** One timing session was started on a loaded machine and thrown away. No CPU seconds are reported here, and
the leaf-net file leaves its CPU column out for the same reason. VAD-CFR runs through the generic variant walk, DCFR through
its own optimised kernel; exp_bench's `/generic` option runs DCFR through the generic walk, so the two costs could be
separated. With no gain in iterations, the timing was skipped.

## Reproduce

In a checkout of commit `c38d9b5` (branch `theta-vad-cfr`), from `theta/`:

```
cargo build --release -p theta-postflop --example exp_bench
THETA_EXP_STOP=0.05 target/release/examples/exp_bench turn_srp 'dcfr,vad-cfr,vad-cfr{warmup=50;initial_optimism=0}' 1500 5
cargo build --release -p theta-api --example vad_leafnet
target/release/examples/vad_leafnet 0 1 'dcfr,vad-cfr{warmup=50;initial_optimism=0}' 2 5 200 60
snake results/vad_cfr_2026-12-21/scripts/sweep.sn results/vad_cfr_2026-12-21/raw/iters.tsv     # the tables above
```

`raw/` (here too): `iters.tsv` (every run: iterations to each target and the last gap), `trajectories.tsv` (the gap at
every check), `leafnet.tsv` (the label spots).
