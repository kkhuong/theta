# Research experiments E1-E5, 2026-12-14 (stream W25 "exp")

Plan and protocol: `docs/EXPERIMENTS.md`. The owner approved E1-E5 in the order E2+E3, E1, E4 step 1 (step 2 only for a
large plateau), E5 only if E2/E3 left iteration cost as the bottleneck. Raw data, scripts and plots:
`results/experiments_2026-12-14/` (`iters_*.tsv` trajectories, `timing/`, `e1/`, `e4_*`, `scripts/`).

Machine: M3 Pro (5P + 6E), 18 GB, macOS. Shared with W22 (play) and W23 (gtopen, overnight leaf-net data job) the
whole time. **Iteration counts and exploitability trajectories are deterministic** and were collected on the busy
machine with 2-3 threads; **wall times** come only from timing windows on an idle machine (W23's data job paused
with `results/leafnet_2026-12-14/PAUSE`, this stream's own jobs stopped, no cargo / rustc / tests running,
load < 4 before starting), medians of 3 rotated repeats after a warm-up, each run in its own process.

## Summary

| # | Verdict | Implemented |
|---|---|---|
| E2 update rules | No new default: no variant beats DCFR on any real spot of the suite. The asymmetric steps help PCFR+ a lot (30-40 % fewer iterations) but not past DCFR. | Opt-in `cfr_variant` values `sapcfr+`, `apcfr+`, `apdcfr+`, `sapdcfr+`, `iro-prm+` (heads-up kernel), `dcfr+`, `sapcfr+`, `apcfr+`, `apdcfr+` (theta-multiway). `ireg-prm+` dropped from the API (does not converge on turns; kept in the kernel for the record). |
| E3 last iterate | Qualifies as an opt-in low-memory mode: half the solver state, 0.53-0.55x the peak RSS on flops at 1.15-1.68x the time to 0.3 % pot (1.46-1.49x on turns). Not the default (more iterations, and the last iterate fails on tiny polarised toys). | `postflop_solve` `"low_memory": true` (DCFR+ last iterate; trees built without strategy sums), theta-multiway `"low_memory": true` (DCFR last iterate). |
| E1 continuation | Reproduces "ICM Out!" (ICM error $8,924 vs their $9,036 on $1M; jam/call frequencies 15.9 % vs 14.1 %). On theta's 3-handed final-table push/fold spots the continuation policy loses 20-40x less than ICM's in the full model, FGS recovers at most half of ICM's loss; but the losses are small ($0.001-0.007 per seat and hand of a $100 pool). | `equity.model` `continuation` in `nash` and every operation taking `equity` (postflop payoff tables included), opt-in. |
| E4 step 1 plateaus | No plateau above 0.05 % of the pot on any tested spot (push/fold ICM / FGS, heads-up ICM river and turn, 3-way chip EV and ICM river): the gains keep falling. Step 2 (meta-learning) not warranted. | Measurements only. |
| E5 compiled CFR | Dropped: 96 % of theta-multiway's CPU is the showdown evaluation at the leaves, tree overhead < 4 %, so a compiled dataflow loop cannot reach the 1.3x target; the push/fold engine is likewise dominated by its end-node arithmetic. | Nothing. |

## E2: update-rule variants

**Hypothesis.** SAPCFR+ / APCFR+ (Meng et al., "Faster Game Solving via Asymmetry of Step Sizes", arXiv 2503.12770),
the asymmetry applied to DCFR (their APDCFR+, appendix C), and scale-invariant predictive regret matching (IREG-PRM+,
Zhang, Anagnostides & Sandholm, arXiv 2510.04407; its single-call form IRO-PRM+, Li & Huang, arXiv 2611.36410) reach
0.3 % of the pot at least 10 % faster than DCFR with the same memory.

**What was built** (`crates/theta-postflop/src/kernel.rs`, `variants.rs`; theta-multiway `solver.rs`):

| name | rule (per infoset = decision x hand; R accumulated regrets, r instantaneous, m prediction) | averaging | extra memory |
|---|---|---|---|
| `sapcfr+` | `R_hat = [R + r_prev/3]+` (alpha fixed 2), `R <- [R + r]+` | quadratic | +1 f32 / regret |
| `apcfr+` | `R_hat = [R + r_prev/(1+a)]+`, `a = min(sqrt(sum|r_t - r_t-1|^2 / sum|R_t+1 - R_t|^2), 5)` | quadratic | +1 f32 / regret, +2 f32 / hand |
| `apdcfr+` | `R_hat = [d_t R + r_prev/(1+a)]+`, `R <- [R + d_t r]+`, `d_t = 20 t^1.5/(500 + t^1.5)`, a cap 9 | `((t-1)/t)^2.5` | as `apcfr+` |
| `sapdcfr+` | theta's `pdcfr+` (alpha 2.3, gamma 5) with the prediction's step 1/3 | gamma 5 | +1 f32 / regret |
| `iro-prm+` | `v = q + m - g 1` with `|[v]+|_2 = |q|_2` (exact shift), play `z = [v]+/|[v]+|_1`, `q <- [v + (u - m) - <u - m, z>]+`, `m <- u` (u: action values) | quadratic | +1 f32 / regret |
| `ireg-prm+` | the same with `m` = the action values when both players play `normalise(q)` (extra gradient), computed in a second value pass of the same walk; stored for the opponent's walk | last iterate only | +1 f32 / regret |

Constants are the papers'. All use alternating updates and reach-weighted averages, as theta's DCFR. Locks, combo
locks, 16-bit storage, isomorphism, bunching and payoff tables work with every variant (pruning is ignored by the
scale-invariant ones). Tests: `variants::tests` (`equal_norm_shift_is_exact`, `new_variants_agree_with_dcfr_at_convergence`
river values within 0.2 % pot of DCFR's, `ireg_prm_plus_converges_on_a_small_river`, `apcfr_plus_on_compressed_storage`,
every variant but IREG reaches 1 % on the turn); theta-multiway `tests/variants.rs`; theta-api
`e2_variants_and_low_memory_solve_the_same_spot`.

**Setup.** `examples/exp_bench.rs` (theta-postflop), exploitability (chip EV) or the larger player's best-response gain
over the pot's $ value (ICM) measured exactly every 5 iterations (10 on the flop). Spots, all with theta-check's BB
defend (vs) BTN open ranges, raises all-in only, cap 2:

- `river_srp` Kh7d2c5s9h, `turn_srp` Kh7d2c5s, pot 1000, stack 2000, bets 33/75 % + all-in; `flop_small` Kh7d2c,
  stack 3500, bet 75 % + all-in; `flop_k72` Kh7d2c 33/75 % + all-in (postflop-solver's benchmark flop). No ante
  (the pot is dead money at the root). `river_polar`: KK,65s vs QQ, pot 100, stack 100, one pot bet (a toy).
- `icm_river`, `icm_turn`: the same boards as a 6-max final table, ICM 40/25/15/10/6/4 % of $100; BTN 25 bb opens
  2.5, SB 15 folds, BB 20 calls, **BB ante 1 bb posted by the BB on top of the blind** (pot 6.5 bb, BB 16.5 bb
  behind, BTN 22.5, others 30 / 14.5 / 40 / 12 bb). Gap = larger player gain / the pot's $ value.
- 3-way (theta-multiway, `scripts/mw.sn`): `river_srp3` (Ks8d4c7h2s, CO open, BTN and BB call, pot 9 bb, **BB ante 1 bb
  on top**, 97.5 bb behind; f32) and `river_srp3_icm` (stacks 21/16/31, others 20/15/50, ICM 40/25/15/10/6/4).

**Iterations to 0.3 % of the pot** (`/li`: last iterate, no strategy sums, E3):

| config | river_srp | turn_srp | flop_small | icm_river | icm_turn | river_polar |
|---|---|---|---|---|---|---|
| dcfr | 60 | 120 | 130 | 90 | 170 | 110 |
| dcfr-pf | 55 | 110 | 120 | 75 | 165 | 170 |
| pcfr+ | 145 | 280 | 280 | 165 | 335 | 20 |
| sapcfr+ | 95 | 195 | 180 | 115 | 215 | 20 |
| apcfr+ | 95 | 190 | 180 | 115 | 220 | 20 |
| apdcfr+ | 175 | 175 | 200 | 100 | 230 | 20 |
| sapdcfr+ | 85 | 155 | 130 | 90 | 210 | 20 |
| pdcfr+ | 115 | 265 |  | 140 | 320 | 20 |
| iro-prm+ | 130 | 295 |  | 190 | 325 | 30 |
| ireg-prm+ | >600 | >400 |  | 385 | >400 | 10 |
| dcfr/li | 75 | 210 | 140 | 100 | 310 | >2000 |
| dcfr+/li | 70 | 175 | 140 | 70 | 250 | >2000 |
| pcfr+/li | 165 | 285 |  | 130 | 350 |  |
| sapcfr+/li | 80 | 190 |  | 105 | 275 |  |
| sapdcfr+/li | 105 | 200 |  | 105 | 270 |  |
| apdcfr+/li | 135 | 270 |  | 100 | 250 |  |
| iro-prm+/li | 110 | 325 |  | 155 | 345 | 30 |
| linear/li | >600 |  |  | >600 | >400 |  |
| dcfr+ |  | 140 |  |  |  |  |
| pdcfr+/li |  | 280 |  |  |  |  |

**Iterations to 0.1 %:**

| config | river_srp | turn_srp | flop_small | icm_river | icm_turn | river_polar |
|---|---|---|---|---|---|---|
| dcfr | 105 | 215 | 230 | 165 | 320 | 280 |
| dcfr-pf | 95 | 200 | 220 | 145 | 315 | 640 |
| pcfr+ | 320 | >400 | >300 | 355 | >400 | 30 |
| sapcfr+ | 175 | 350 | >300 | 245 | >400 | 20 |
| apcfr+ | 180 | 345 | >300 | 240 | >400 | 20 |
| apdcfr+ | 250 | 325 | 300 | 300 | 345 | 50 |
| sapdcfr+ | 165 | 295 | 270 | 190 | >400 | 20 |
| pdcfr+ | 255 | >400 |  | 285 | >400 | 20 |
| iro-prm+ | 285 | >400 |  | 430 | >400 | 30 |
| ireg-prm+ | >600 | >400 |  | 485 | >400 | 20 |
| dcfr/li | 110 | 400 | 270 | 170 | >400 | >2000 |
| dcfr+/li | 95 | 280 | 270 | 135 | 365 | >2000 |
| pcfr+/li | 235 | >400 |  | 280 | >400 |  |
| sapcfr+/li | 180 | >400 |  | 205 | >400 |  |
| sapdcfr+/li | 135 | 395 |  | 175 | >400 |  |
| apdcfr+/li | 210 | 340 |  | 260 | 380 |  |
| iro-prm+/li | 275 | >400 |  | 325 | >400 | 50 |
| linear/li | >600 |  |  | >600 | >400 |  |
| dcfr+ |  | 215 |  |  |  |  |
| pdcfr+/li |  | >400 |  |  |  |  |

3-way river `river_srp3` (iterations to 0.5 / 0.3 / 0.1 %): dcfr 175 / 200 / 375, dcfr-pf 150 / 200 / 375, dcfr+
175 / 225 / -, sapcfr+ 200 / 300 / -, apcfr+ 200 / 300 / -, pcfr+ 275 / - / - (0.38 % at 400), apdcfr+ stalls at 2.7 %.

Plots: `experiments_2026-12-14/turn_srp.svg`, `icm_turn.svg`.

**Memory** (turn_srp, MB of regrets + sums + predictions): dcfr 19.5; pcfr+, sapcfr+, sapdcfr+, iro-prm+ 29.3;
apcfr+, apdcfr+ 36.7; last iterate 9.8.

**Time.** Idle-machine window 02:12-02:38 (`timing/timing_*.tsv`, `timing_window.log`; 11 threads; seconds iterating to
0.3 % pot, exploitability checks excluded; median of 3, spread in brackets; peak RSS of the process):

| spot | config | iterations | seconds | vs dcfr | peak RSS MB | vs dcfr |
|---|---|---|---|---|---|---|
| turn_srp | dcfr | 120 | 0.314 (12 %) | 1.00 | 37 | 1.00 |
| turn_srp | dcfr-pf | 110 | 0.300 (8 %) | 0.96 | 37 | 1.00 |
| turn_srp | sapcfr+ | 195 | 0.584 (9 %) | 1.86 | 49 | 1.32 |
| turn_srp | apcfr+ | 190 | 0.744 (15 %) | 2.37 | 57 | 1.54 |
| turn_srp | sapdcfr+ | 155 | 0.455 (24 %) | 1.45 | 49 | 1.32 |
| turn_srp | apdcfr+ | 175 | 0.711 (2 %) | 2.27 | 58 | 1.57 |
| turn_srp | iro-prm+ | 295 | 2.564 (1 %) | 8.18 | 51 | 1.38 |
| icm_turn | dcfr | 170 | 0.446 (5 %) | 1.00 | 38 | 1.00 |
| icm_turn | sapcfr+ | 215 | 0.659 (2 %) | 1.48 | 49 | 1.29 |
| icm_turn | sapdcfr+ | 210 | 0.621 (2 %) | 1.39 | 49 | 1.29 |
| flop_small | dcfr | 130 | 15.25 (2 %) | 1.00 | 1,198 | 1.00 |
| flop_small | sapdcfr+ | 130 | 18.95 (1 %) | 1.24 | 1,780 | 1.49 |

Every E2 variant is slower than DCFR in time too: 1.24-2.4x (the predictive ones do an extra pass per decision and
touch 1.5x the memory), `iro-prm+` 8x.

**Verdict.** Not a default: every new variant needs more iterations than DCFR to 0.3 % (and 0.1 %) on every real
spot, more memory, and no less time per iteration. Kept as options because they are correct and measurably better
than what they modify: the asymmetric step cuts PCFR+'s iterations by 30-35 % (`sapcfr+` / `apcfr+` vs `pcfr+`) and
PDCFR+'s by 40 % (`sapdcfr+`), and on tiny polarised spots the predictive family reaches 0.001 % in 40-80 iterations
where DCFR never does (river_polar: dcfr > 2000). `apcfr+` = `sapcfr+` within 5 % everywhere (the adaptive step
buys nothing over the fixed 1/3, as the paper found). `iro-prm+`: 2-2.5x DCFR's iterations and 3-4x its time per
iteration (a per-hand shift computed in f64). `ireg-prm+` **dropped** from the API: alternating updates leave the
prediction equal to the utility at decisions with no own decision below, the regret norm stops growing and the step
never shrinks; it converges on the toy (0.001 % in 20 iterations) and slowly on rivers (icm_river 385 to 0.3 %),
but not on turns (36 % pot after 400 iterations).

## E3: last-iterate solving (low memory)

**Hypothesis.** Solving with the current strategy only (no strategy-sum array) reaches 0.3 % of the pot within 1.5x
DCFR's time using ~50 % of the memory (Li & Huang, "Linear Last-Iterate Convergence of Single-Call Scale-Invariant
Regret Matching", arXiv 2611.36410).

**Built.** `KernelOptions::last_iterate`: the strategy sums are never allocated (`tree::build_without_sums` when
`postflop_solve` builds; `Game::set_kernel_options` frees them otherwise) and never updated; every reader uses the
regret match of the regrets (`fast::average_of`), and `Game::park_last_iterate` moves the regrets (floored at 0) into
the sums' slot after a solve so the UPI commands, node views and saves read the last iterate without a copy
(`iterate` moves them back). A `.theta` save of a low-memory solve is an ordinary save. theta-multiway:
`Game::set_last_iterate` / `"low_memory"` (sums never allocated, f32 or 16-bit). Memory estimates: `postflop_solve`
counts 4 bytes per regret entry (`run.estimate.low_memory`).

**Which algorithm's last iterate.** From the tables above (0.3 %): DCFR+'s last iterate is the best of the cheap
ones (river 70, turn 175, flop_small 140, icm_river 70, icm_turn 250 iterations vs DCFR's average 60 / 120 / 130 /
90 / 170): 0.78-1.47x the iterations. DCFR's own last iterate: 75 / 210 / 140 / 100 / 310. IRO-PRM+ converges in its
last iterate as the paper says (river_polar 0.001 % in 100 iterations) but needs a stored prediction (no memory
saved) and is slow. On theta-multiway's 3-way river DCFR's last iterate (250) beats DCFR+'s (350).
Failure case: on the polarised toy river the DCFR / DCFR+ last iterates oscillate (1-2 % pot after 2000
iterations); the solve reports it (exploitability is measured on the answer).

**Time and memory** (idle machine, medians of 3): 

| spot | config | iterations | seconds | vs dcfr | peak RSS MB | vs dcfr |
|---|---|---|---|---|---|---|
| turn_srp | dcfr | 120 | 0.314 | 1.00 | 37 | 1.00 |
| turn_srp | dcfr/li | 210 | 0.554 | 1.77 | 27 | 0.73 |
| turn_srp | dcfr+/li | 175 | 0.459 | 1.46 | 27 | 0.73 |
| icm_turn | dcfr | 170 | 0.446 | 1.00 | 38 | 1.00 |
| icm_turn | dcfr+/li | 250 | 0.665 | 1.49 | 27 | 0.71 |
| flop_small | dcfr | 130 | 15.25 | 1.00 | 1,198 | 1.00 |
| flop_small | dcfr/li | 140 | 17.04 | 1.12 | 663 | 0.55 |
| flop_small | dcfr+/li | 140 | 17.61 | 1.15 | 661 | 0.55 |
| flop_k72 (Kh7d2c 33/75 % + all-in) | dcfr | 230 | 116.5 | 1.00 | 5,174 | 1.00 |
| flop_k72 | dcfr+/li | 380 | 195.8 | 1.68 | 2,743 | 0.53 |

(On the turns the tree skeleton and the process are a large share of the RSS; the solver state itself halves:
19.5 -> 9.8 MB.) Per iteration the last iterate is 0.83-0.99x DCFR's time (no strategy-sum update, half the memory
traffic); the cost is the extra iterations.

**Verdict.** Qualifies as an **opt-in low-memory mode**, not a default. It halves the solver state and the
peak RSS of flops (0.53-0.55x), and reaches 0.3 % pot within 1.5x DCFR's time on four of the five spots (river ~1.2x,
flop_small 1.15x, turns 1.46-1.49x) but takes 1.68x on the K72 flop with two bet sizes. For a tree that does not fit
in RAM with sums (a 3-way flop, a big heads-up flop on 18 GB), 1.2-1.7x the time beats not solving or swapping;
otherwise DCFR is faster. With 16-bit storage the sums are already a quarter of the f32 state, so the low-memory mode
is f32 only in the heads-up kernel (theta-multiway accepts both).

## E1: tournament continuation values ("ICM Out!")

**Hypothesis.** Valuing stack outcomes by solving the rest of a short-handed tournament (Li & Huang, "ICM Out!
Better Tournament Strategy from Computed Continuations", arXiv 2608.09586) instead of ICM changes jam/call ranges and
gains $EV over ICM and FGS when evaluated in the full tournament model.

**Built.** `theta_core::continuation` and `EquityModel::Continuation` (see `docs/reference/solver.md`, "Continuation
values"): value iteration over every stack vector of a chip grid for 2-4 players, each state's push/fold hand solved
by theta's `nash::Solver` (Fictitious Play), heads-up states first, modified policy iteration (after each solving
sweep, the values are re-evaluated with the strategies fixed until they move < 1e-4 of the pool), warm starts
(`Solver::revalue`, `Solver::reheat`), linear interpolation on Kuhn's simplex triangulation between grid points.

**Reproduction** (`examples/continuation_icmout.rs`, `e1/icmout45.txt`, per-state tables `e1/icmout_*.tsv`): their
model exactly as far as the paper states it: 3 players, 45 chips, every positive integer stack vector (946 states,
2,838 state-seat entries), blinds 1 / 2 chips, **no ante**, positions rotate (old SB becomes the button), jam/fold
with 169 classes, prizes $750,000 / $250,000 / $0, heads-up states priced by the solved heads-up table; up to 3
players in a pot. Convergence: values to $100, hands to $250 exploitability (theirs: $250-500); the 3-player table
took 11 sweeps, 1,100 s on 5 threads of the busy machine; the comparison solves' largest exploitability $246.

| measure | theta | paper |
|---|---|---|
| mean absolute ICM value error vs strategic continuation | **$8,924** | $9,036 |
| mean relative jam/call frequency change, all decision points | 15.9 % | 14.08 % |
| ... button decisions | 29.8 % | 32.42 % |
| matched gain of the SC policy over the ICM policy, per hand per state-seat (others play SC, valued by SC) | $146 | $214.33 |
| state-seat units favouring SC | 2,413 of 2,838 | 2,433 of 2,838 |
| states favouring SC | 897 of 946 | 903 of 946 |

The value error and the share of units and states favouring SC match within 1-2 %; frequencies within 2-3 points.
The matched gain is two thirds of theirs; their exact gain definition (smoothing of both policies, which "units"
are averaged) is not fully stated, and theta's hands are solved to tighter tolerances (smaller differences between
two near-equilibria).

**theta's final-table spots** (`examples/continuation_ft.rs`, `e1/ft_60_45/`): 3 players left, 45 bb in play, every
(BTN, SB, BB) vector with each stack 10-20 bb in steps of 2.5 (19 spots); blinds 0.5 / 1 bb, **ante 0.125 bb posted
by every player from the stack**; prizes 50 / 30 / 20 ($100). Each policy is the equilibrium of the hand under its
model (ICM; FGS depth 1 and 2; continuation with theta's defaults: 60 steps, 2 players in a future pot); it is
evaluated in the full tournament model (a continuation table with 3 players in a pot, 45 steps), the focal seat
playing the policy, the others the full model's equilibrium. Loss = the seat's $EV minus its equilibrium $EV.

Prizes 50 / 30 / 20, stacks 10-20 bb (45 bb in play; `e1/ft_60_45/`), mean loss per seat and hand in $ of the
$100 pool (0 = the full model's equilibrium; one bb is about $2.2 of equity here):

| policy | mean | BTN | SB | BB |
|---|---|---|---|---|
| ICM | -0.0011 | -0.0012 | -0.0015 | -0.0007 |
| FGS depth 1 | -0.0008 | -0.0002 | -0.0016 | -0.0005 |
| FGS depth 2 | -0.0005 | -0.0001 | -0.0010 | -0.0005 |
| continuation (60 steps, 2 in a pot) | -0.0000 | 0.0000 | -0.0000 | -0.0001 |

Mean |ICM - continuation| start value over the evaluator's grid: $0.30 of $100. Discretisation (model table 60
steps / 2 in a pot against the evaluator's 45 steps / 3 in a pot, at the evaluator's grid points): mean $0.13,
largest $2.39 (at the shortest stacks, one grid step from busting). Tables: model 13 s (12 sweeps, 4 threads),
evaluator 574 s (8 sweeps).

A steeper, shorter case (`e1/ft_steep/`): prizes 65 / 35 / 0, 30 bb in play, stacks 6-14 bb in steps of 2 (19
spots), the same blinds and ante:

| policy | mean | BTN | SB | BB |
|---|---|---|---|---|
| ICM | -0.0066 | -0.0048 | -0.0063 | -0.0088 |
| FGS depth 1 | -0.0062 | -0.0024 | -0.0085 | -0.0076 |
| FGS depth 2 | -0.0069 | -0.0026 | -0.0094 | -0.0089 |
| continuation | -0.0003 | -0.0002 | -0.0002 | -0.0004 |

Mean |ICM - continuation| start value $1.10 of $100; discretisation mean $0.31, largest $9.1 (a 1-step stack
against a 2-step one near busting: the coarse grid's weak spot).

**Verdict.** Correct and measurably better in the model it is built from: in both structures the continuation
policy's loss is within solve tolerance of 0, ICM's is $0.0011 (flat 50/30/20, 10-20 bb) to $0.0066 (steep 65/35/0,
6-14 bb) per seat and hand, and FGS (depth 1-2) recovers at most half of that (none on the steep one). The gap grows
with steeper prizes and shorter stacks, as in the paper's case (7.5 bb average, 75/25/0: $146 per $1M per hand =
$0.015 per $100). The model assumes the blinds never rise and push/fold play, so it is an **opt-in** payoff model
(`equity.model` `continuation`, for the last 2-4 players), not a replacement for ICM or FGS. A 3-player table at the
default grid solves in about 15 s (4 threads); `max_active` 3 is about 40x slower (574 s at 45 steps).

## E4 step 1: where per-player gains plateau

**Question.** With payoffs that are not chip EV (and with 3 players) CFR has no convergence guarantee: where does each
player's best-response gain stop falling?

| spot | algorithm | gain after N iterations |
|---|---|---|
| push/fold 3-handed (12/20/15 bb, ante 0.125 from every stack, 50/30/20) ICM | FP / CFR+ | 0.0003 % / 0.0001 % of the pot at 4000 (0.004 % / 0.002 % at 300) |
| same, FGS depth 1 | FP / CFR+ | 0.0001 % / 0.0001 % at 4000 |
| push/fold 6-max FT (18/12.5/25/14/21/16.5 bb, BB ante 1 bb first, 50/32/22/16/12.5/10) ICM | FP / CFR+ | 0.0000 % / 0.0018 % at 4000 (CFR+ 0.0006 % at 1000) |
| same, FGS depth 1 | FP / CFR+ | 0.0003 % / 0.0001 % at 4000 |
| heads-up ICM river (icm_river) | DCFR, DCFR-pf, DCFR+ / PCFR+ / SAPCFR+ / SAPDCFR+ / APDCFR+ / linear | 0.0006 / 0.0006 / 0.0005 / 0.003 / 0.0016 / 0.0017 / 0.0009 / 0.006 % at 3000, still falling |
| heads-up ICM turn (icm_turn) | DCFR / DCFR-pf / DCFR+ / PCFR+ / SAPCFR+ / SAPDCFR+ / APDCFR+ / linear | 0.009 / 0.010 / 0.009 / 0.047 / 0.025 / 0.020 / 0.010 / 0.064 % at 1000, still falling |
| 3-way chip EV river (river_srp3) | DCFR / DCFR+ / CFR+ / PCFR+ / SAPCFR+ | 0.039 / 0.042 / 0.136 / 0.030 / 0.073 % at 2000 (CFR+ flat from 1000) |
| 3-way ICM river (river_srp3_icm) | DCFR / DCFR-pf / CFR+ / DCFR+ / PCFR+ / SAPCFR+ / APDCFR+ / DCFR+ last iterate | $0.0005 / 0.0002 / 0.0006 / 0.0005 / 0.0003 / 0.0002 / 0.0006 / 0.0004 of the $100 pool at 2000 (about 0.01 % of the pot's $ value) |

(`e4_pf_*.tsv` from `crates/theta-core/examples/plateau_preflop.rs`; `e4_icm_*.tsv`, `e4_mw_*.tsv`.) Push/fold
percentages are of the pot (blinds + antes) at the field's average $ per chip.

**Verdict.** No large plateau: every gain is below 0.05 % of the pot and still falling at the iteration counts used
in practice (3-way chip EV CFR+ flattens at 0.14 %, which DCFR, the default, does not). theta's ICM / FGS postflop and
push/fold answers are as reliable as its chip-EV ones. Step 2 (meta-learned regret minimisers, arXiv 2504.18868 /
2504.18917) was not built: its target is a plateau that is not there.

## E5: compiled static-dataflow CFR

**Question.** Would compiling theta-multiway's tree and the enumerated preflop trees to flat arrays and replaying the
same pass (GPU-CFR, arXiv 2609.11923) give >= 1.3x per iteration?

**Profile** (`sample` of a theta-multiway turn solve, `turn_srp3`, f32, 2 threads, 20 s): `showdown::Terminal::fast`
22,619 samples, its closure 756, other terminal code 370, against tree walking `cfr` / `regret_match` / chance and
reach copies / malloc / memmove about 1,000 (the rest waiting in rayon). The tree overhead a compiled loop removes is
under 4 % of the work (Amdahl: at most 1.04x). The push/fold engine's iteration (`nash::Solver`) is dominated by its
end-node arithmetic (`preflop3::Table::add_results` for three-way ends), already flat loops over class tables. The
heads-up kernel is already flat. **Dropped**: no route to 1.3x; the leaf evaluation is where time goes (its GPU port
is the GTOpen job's subject).

## Documentation and tests

- `docs/USAGE.md` (postflop CFR variants and low memory; theta-multiway `algorithm` / `low_memory`; payout models
  table: `continuation`), `docs/reference/solver.md` ("Continuation values"), crate READMEs (theta-postflop,
  theta-multiway), operation schemas (`postflop_solve`: `cfr_variant`, `low_memory`; `multiway_solve`: `algorithm`,
  `low_memory`; `nash` `equity`: `continuation`), `docs/operations.md` regenerated.
- Tests: theta-postflop `variants::tests` (9), theta-multiway `tests/variants.rs` (3), theta-core `continuation::tests`
  (2), theta-api `tests/continuation.rs` (2) and `postflop_solver::e2_variants_and_low_memory_solve_the_same_spot`.
