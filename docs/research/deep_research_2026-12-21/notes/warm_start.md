# Warm starting and transfer for CFR-family solvers (for Theta's leaf-net label generation)

Scope: seeding a solve from a related solved game or a learned prediction, so it reaches the same exploitability target
in fewer iterations. Theta context: vector-form DCFR (alpha 1.5, negative regrets x0.5, strategy sums x((t-1)/t)^2,
alternating updates); a strategy-based warm start from the previous solved spot on the same flop (same tree, different
ranges/SPR), solved to 2 % of the pot, showed no fewer iterations at a 20-iteration check cadence.
Theta code read: `crates/theta-postflop/src/warm.rs`; Theta's own earlier measurements:
[results/warm_start_2026-12-18/README.md](../../../../results/warm_start_2026-12-18/README.md) (cited below as "Theta results 2026-12-18").

---

## 1. Brown & Sandholm strategy-based warm starting (2016) and its predecessors: how regrets are rebuilt, how much weight, guarantees, gains

### Takeaway
Brown & Sandholm (AAAI 2016) set the average strategy to the input strategy with weight T and set **substitute regrets
whose size is tied to CFR's regret bound (which grows like sqrt(T)), chosen bottom-up between the input strategy's own
value and a best response**, then pick T from a short cold run's convergence curve. Their only measured win is coarse
abstraction / MCCFR -> full game in Flop Texas Hold'em; warm-starting from CFR's own average showed "almost no
performance difference" (lossless, not faster). Theta's `Method::Strategy` is a different, simpler recipe (ReBeL-style:
T x one iteration's regrets), which is linear in T, not sqrt(T), and that is the likely reason it hurt when weighted as
5-40 iterations.

### Cited Findings
- **(2016) Core claim.** "Our approach requires only a strategy for each player, and accomplishes the warm start at the
  cost of a single traversal of the game tree. The method provably warm starts CFR to as many iterations as it would
  have taken to reach a strategy profile of the same quality as the input strategies, and does not alter the
  convergence bounds." — [Brown & Sandholm, AAAI 2016 (PDF)](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- **(2016) Setting only the starting strategy fails.** Example: payoff matrix [1 0; 0 2], warm strategy (0.67, 0.33)
  for both (near the equilibrium (2/3, 1/3)). Starting from it without regrets gives regrets (0.0023, -0.0067), so
  iteration 2 plays (1, 0) / (0, 1) and regret jumps to (0.0023, 1.9933): "no better than starting from scratch...
  comparable to warm starting gradient descent by setting the initial point close to the optimum, but not reducing the
  step size." Regrets must add "inertia". — [Brown & Sandholm 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- **(2016) Reconstruction.** Average strategy set to sigma (weight T). Regret of action a after T iterations would be
  T*u_i(a, sigma_-i) minus sum_t u_i(sigma^t); the second term is unknown, so it is replaced by T*v' (a "substitute
  value"). Constraints: (i) v'_1 + v'_2 <= 0 (so the equilibrium theorem still holds), and (ii) every infoset's
  substitute regrets must satisfy CFR's per-infoset bound sum_a (R+)^2 <= pi_-i(I) Delta(I)^2 |A(I)| T (eq. 8/16).
  Substitute regret R'_T(I,a) = T (v'(I,a) - v'(I)); substitute action values are computed bottom-up from successors'
  substitute infoset values ("resembles a best-response calculation"; a true best response "would likely violate"
  constraint (i)). Practical choice: one parameter lambda_i per player with
  sum_a (v'(I) - v'(I,a))_+^2 = lambda_i pi_-i(I) Delta(I)^2 |A(I)| T, lambda found by binary search so v'_1 + v'_2 is
  close to 0 and not positive; "performance is not very sensitive to the choice of lambda". They note a tighter
  estimate of (r^t)^2 than pi_-i Delta^2 "may lead to even better performance". — [Brown & Sandholm 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- **(2016) Guarantee (Theorem 2 / Corollary 1).** After T' further CFR iterations, the combined profile
  (T sigma + T' avg)/(T + T') is an epsilon-equilibrium with the same bound as T + T' cold iterations (bound ~
  1/sqrt(T + T')). Lossless: warm starting from the average of T cold CFR iterations can warm start to T. —
  [Brown & Sandholm 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- **(2016) Choosing T.** The theoretical maximum T "would perform very poorly because CFR tends to converge much faster
  than its theoretical bound". Instead fit f(T) = exploitability after T cold iterations from a short cold run (10
  iterations), invert it: T = g(sigma) = iterations cold CFR needs to reach sigma's exploitability. In FTH they fitted
  exploitability ~ 10.82/T, so T = 10.82/x. — [Brown & Sandholm 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- **(2016) Measured results.** (a) Random 100x100 matrix games: "warm starting every iteration" from the average
  strategy alone performs "virtually identical to CFR" (so regrets need not be stored in that setting). (b) Flop Texas
  Hold'em (limit, 2 rounds): resetting after 100/500/2,500 CFR iterations and warm starting to 97/490/2,310
  (lambda 0.08/0.05/0.02): "almost no performance difference between warm starting and not warm starting". (c) MCCFR on
  a 5,000-bucket flop abstraction for six core minutes, then warm start of full-game CFR to T = 70 (lambda 0.08):
  "quickly reaching a good strategy while converging as fast as CFR in the long run". No speedup factor is stated in
  the text (only a figure). Later iterations were only 50 % cheaper than the first ones in their implementation, so
  skipping early iterations bought less than in pruning-heavy setups. — [Brown & Sandholm 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- **(2014) Regret transfer for changed payoffs (same tree).** Regrets from game 1 are reused in game 2 with weight w:
  after T2 new iterations the bound equals that of w*T + T2 cold iterations; w is set from how much the regrets change
  (delta_i). Leduc: after 1,000,000 CFR iterations, bet sizes changed (2 -> 2.1, 4 -> 4.1); w = 0.125, "equivalent to
  about 125,000 iterations" of head start. Transferring with w = 1 "helped briefly but was worse than starting from
  scratch in the long run"; discounted transfer had no long-run harm. — [Brown & Sandholm, "Regret Transfer and
  Parameter Optimization", AAAI 2014 (text)](https://object.cloud.sdsc.edu/v1/AUTH_da4962d3368042ac8337e2dfdd3e7bf3/ml-papers-txt/AAAI/2014/regret_transfer_and_parameter_optimization__a70e1dad.txt)
- **(2020) ReBeL's simplified version (the one Theta's `Method::Strategy` resembles).** "That technique [B&S 2016]
  requires careful parameter tuning... We instead use a simplified warm start technique in which an exact best
  response to the policy profile is computed. That best response results in instantaneous regrets at each infostate.
  Those regrets are scaled up by a factor of 15 to imitate 15 CFR iterations. Similarly, the average policy effectively
  assumes that the warm start policy was played for the first 15 iterations." The policy comes from a policy network;
  shown in a TEH convergence figure ("Self-Play Value/Policy Net"), no numeric speedup in the text. Subgames solved with
  CFR-AVG (not DCFR). — [Brown, Bakhtin, Lerer, Gong, "Combining Deep RL and Search for Imperfect-Information Games"
  (ReBeL), NeurIPS 2020, App. J](https://arxiv.org/pdf/2007.13544)
- **Theta's implementation (read from code).** `Method::Strategy` writes the mapped strategy as the regrets (so
  iteration 1 plays it), runs one iteration at DCFR clock 1 (discounts 0), so regrets become sigma's own instantaneous
  regrets in the new game (value of each infoset = sigma's own value, i.e. B&S's lowest admissible u') and sums become
  sigma reach-weighted; then `rescale` multiplies positive regrets, negative regrets and sums by what `equivalent`
  iterations of a fixed strategy would leave under DCFR's discounts, and sets the clock to `equivalent` (default 2). —
  `crates/theta-postflop/src/warm.rs` (lines 427-438, 524-533)
- **Theta's own measurement (2026-12-18, coarse -> fine tree).** "Strategy-based warm start... weighted as 5-40
  iterations it is far worse (280-2,380 iterations to 0.3 % on Ks7d2c4h): DCFR keeps positive regrets almost
  undiscounted, so T x the mapped strategy's large regrets take about T iterations to unlearn. Weighted as 1-3
  iterations it equals a cold solve (200-230)." Regret transfer (copy, weight 0.3, no sums) was the best variant:
  0.75-0.91x iterations on turns, 0.69x on one flop, but through `postflop_solve` the median wall time was 1.03x
  (0.72-1.26x), and "DCFR's own non-monotone convergence moves them as much (a cold solve's clock started at 3 instead
  of 0 saved 17 % on one turn)". — Theta results 2026-12-18 ([results/warm_start_2026-12-18/README.md](../../../../results/warm_start_2026-12-18/README.md))

### Inferences
- Theta's `Method::Strategy` is ReBeL's recipe with sigma's own value instead of a best response, not B&S's lambda
  recipe. The magnitude difference matters: B&S size the substitute regrets to CFR's regret **bound**, which grows as
  sqrt(T); "T x one iteration's instantaneous regret" grows linearly in T. A real cold solve at clock T has cumulative
  regrets much smaller than T x (the regret of a fixed, non-equilibrium strategy), because its iterates have been
  cancelling each other. So `equivalent = T` with T >= 5 gives far too much inertia in the wrong direction (towards
  sigma's best-response deviations), which matches the 280-2,380 iteration result. With T = 1-3 it is a cold solve with
  a slightly different first iterate. Neither setting can show a gain.
- Also, regret matching on sigma's own instantaneous regrets does **not** play sigma on the next iteration; it plays
  roughly "the actions that beat sigma" (B&S's overshoot example). Only the strategy sums carry sigma, and in DCFR those
  are erased (section 2). So after `Method::Strategy`, the next current iterate is not the warm strategy at all.
- Hypothesis to check in Theta's kernel (not verified): with alternating updates, the second player's regrets in the
  warm iteration are computed against the first player's already-updated strategy (RM of sigma's regrets), not against
  sigma, so the second player's warm regrets describe a different profile.

### Gaps
- B&S's extended version with appendix ([CMU copy](https://www.cs.cmu.edu/~sandholm/warmStart.aaai16.withAppendixAndTypoFix.pdf))
  could not be fetched (CMU servers timed out); the exact sign convention of eq. 16 in the AAAI print has a known typo
  fix there.
- No source reports a B&S-style warm start combined with DCFR or CFR+ with measured iteration savings.

---

## 2. Warm starts under discounting (DCFR / CFR+ / PCFR+): what survives, how to set the starting clock

### Takeaway
DCFR is designed to forget early iterations, and it forgets a warm start the same way. With Theta's parameters, a warm
start's strategy sums are worth (T0/T)^2 of the final average (about 0 % at the end), its negative regrets vanish in
about ten iterations, and its positive regrets keep a constant fraction. So under DCFR a warm start can only help
through the **current iterate's trajectory** (the positive regrets), and the starting clock T0 mainly sets how slowly
the warm regrets are overwritten. No published paper measures this combination; Theta's own data are the best
evidence.

### Cited Findings
- **(2019) Why DCFR discounts.** Motivating example: actions worth 0, 1 and -1,000,000; after one uniform iteration
  regrets are 333,333, 333,334 and 0, and CFR/CFR+ need 471,407 iterations to play the best action with 100 %;
  "Discounting the first iteration over time would dramatically speed convergence... bad actions may be chosen
  throughout a run, and discounting may be useful far beyond the first few iterations." DCFR(3/2, 0, 2) "matches or
  outperforms CFR+ across the board. The improvement is usually a factor of 2 or 3" (HUNL subgames); the variant that
  zeroes negative regrets "can produce a spike in exploitability that takes many iterations to recover from". The
  paper also notes discounting was earlier used "for situations where the game structure changes, for example due to
  interleaved abstraction and equilibrium finding (Brown and Sandholm 2014; 2015b)". — [Brown & Sandholm, "Solving
  Imperfect-Information Games via Discounted Regret Minimization", AAAI 2019](https://arxiv.org/pdf/1809.04040)
- **Theta's DCFR = DCFR(3/2, 0, 2)**: beta = 0 gives negative regrets x t^0/(t^0+1) = x0.5 per iteration, gamma = 2
  gives sums x(t/(t+1))^2 (Theta writes ((t-1)/t)^2 at clock t). — [DCFR paper](https://arxiv.org/pdf/1809.04040)
- **(2014) Over-weighted transfer hurts in the long run** (w = 1 worse than scratch; w = 0.125 good). —
  [Brown & Sandholm 2014](https://object.cloud.sdsc.edu/v1/AUTH_da4962d3368042ac8337e2dfdd3e7bf3/ml-papers-txt/AAAI/2014/regret_transfer_and_parameter_optimization__a70e1dad.txt)
- **Theta 2026-12-18**: regret transfer at weight 1 with sums: 1.20-1.79x iterations (worse); weight 0.3, no sums: best
  (0.75-0.91x on turns); weight 0.1: ~1.0x. The "edit the tree" test: a solved turn plus one added size "starts at
  3.3 % and needs 200 more iterations to 0.3 % (a cold solve 240). DCFR's convergence from a few % of the pot down to
  0.3 % takes about as long from a nearly solved start as from scratch." — Theta results 2026-12-18

### Inferences (arithmetic on Theta's stated schedule; not from a paper)
- **Strategy sums:** a sum accumulated by clock T0 is multiplied by prod_{t=T0+1..T} ((t-1)/t)^2 = (T0/T)^2 by clock T.
  Warm sums worth T0 = 2-20 iterations, when the solve stops at T = 100-300, keep 0.004 %-4 % of their weight against
  the later iterations' own sums (which are themselves weighted ~t^2). B&S's main carrier (average strategy = sigma
  with weight T) therefore contributes essentially nothing to Theta's final answer; copying sums is pointless and
  slightly harmful (it delays the clean t^2 average), which agrees with Theta finding "no sums" best.
- **Negative regrets:** x0.5 each iteration, so warm negative regrets are ~0.1 % of their size after 10 iterations.
  A best-response-style warm start (ReBeL's), whose information sits mainly in negative regrets (the best action has 0,
  the others negative), is erased by DCFR in ~10 iterations.
- **Positive regrets:** factor prod t^1.5/(t^1.5+1) ~ exp(-2(T0^-0.5 - T^-0.5)): starting at clock 2 keeps ~25 % of
  them at the end, starting at clock 20 keeps ~65 %; meanwhile new positive regrets accumulate at roughly one
  iteration's regret each. So the warm positive regrets are never discounted away; if they are too big (T0 large and
  linear-in-T scaling) the solve must out-accumulate them, which is the "take about T iterations to unlearn" effect.
- **Setting the clock:** B&S's rule (T0 = the cold iteration count at which a cold solve reaches the warm strategy's
  exploitability in the new game) is the principled starting point; it needs one best-response pass on the warm
  start (Theta already measures exploitability exactly) and a stored cold exploitability-vs-iteration curve for that
  class of spot. If the warm strategy's exploitability in the new spot is worse than where a cold solve is after
  ~10-20 iterations, T0 is that small and no gain is possible at a 20-iteration cadence.
- **Predictive alternative:** in PCFR+, previous-solve information can enter as the *prediction* (e.g. the previous
  spot's last instantaneous regrets) rather than as the initial regrets; predictive regret matching keeps its
  guarantees for any bounded prediction (see section 3, Sychrovsky et al.), so a bad prediction costs speed, not
  correctness. Theta runs DCFR, not PCFR+, so this would be a kernel change.

### Gaps
- No paper found that measures warm starting with DCFR, CFR+ or PCFR+ specifically, or that derives the right
  starting clock under discounting. The DCFR text found does not discuss warm starts beyond the one sentence above.

---

## 3. Learned initializations, meta-learning and equilibrium transfer between similar games

### Takeaway
The only strong published result for transfer between similar poker games is Harris et al. (ICLR 2023): up to an order
of magnitude on Libratus river endgames with varied stacks, but with **OGD at a fixed step size**, an algorithm whose
speed depends heavily on where it starts and which is much slower than DCFR to begin with. Meta-learned regret
minimizers (Sychrovsky et al. 2023-2025) give >10x for CFR on river subgames but only small gains over CFR+ (50 vs 54
iterations to 0.05). Neural warm starts (ReBeL, Double Neural CFR) exist but report no clean iteration savings for a
tabular discounted solver. Nothing published shows a learned or transferred warm start beating a well-tuned DCFR by a
large factor.

### Cited Findings
- **(2022/ICLR 2023) Meta-learning in games.** First meta-learning guarantees for zero-sum games: with OGD and
  initialization by follow-the-leader over previous games' equilibria, iterations to an O(eps) equilibrium on average
  are <= 2 V_NE^2/eps^2 + O(log T / (T eps^2)), where V_NE measures how far apart the games' equilibria are; when the
  equilibria lie within a ball of relative diameter sqrt(delta), the gain is at least 1/delta. Experiments: two public
  Libratus river endgames (A: pot 3,700, ~6.7k decision points per player; B: pot 500, ~16k), 200 tasks each, stacks
  varied (random multiples of 100 in [1,000, 20,000], sorted 100..20,000, or alternating), OGD with eta = 0.01, 1,000
  iterations per game: meta-learned initialization gives "up to an order of magnitude better performance compared to
  vanilla OGD". "When stacks are sorted, initializing to the last iterate of the previous game obtains the best
  performance, whereas when stacks are alternated or random, initializing according to Theorem 3.1 [average of past
  optima] performs best." — [Harris, Anagnostides, Farina, Khodak, Wu, Sandholm, "Meta-Learning in Games", ICLR 2023
  (arXiv 2209.14110)](https://arxiv.org/abs/2209.14110)
- **(2023/2024) Learning not to regret.** Neural Predictive Regret Matching, meta-learned on a distribution of games,
  keeps regret-minimization guarantees on any game; "more than tenfold improvements" over non-meta-learned
  counterparts on river poker (on the training distribution). — [Sychrovsky, Sustr, Davoodi, Bowling, Lanctot, Schmid,
  arXiv 2303.01074 (v2 Feb 2024)](https://arxiv.org/abs/2303.01074)
- **(2025) Meta-learning in self-play regret minimization.** NPCFR(+) (LSTM, trained offline over T = 32 steps) on NLHE
  river subgames (stack 9 blinds, fold/check/pot/all-in, 24,696 infostates, public cards uniform, beliefs as in
  DeepStack): iterations to exploitability 0.5: NPCFR 4 vs CFR 11; to 0.05: NPCFR 44 vs CFR 162, but **NPCFR+ 50 vs
  CFR+ 54**. Per step ~3x slower than the plain algorithms (~10 ms). Out of distribution performance "deteriorates
  significantly"; meta-training took ten hours for extensive-form games; "the learned predictions are not more accurate
  than the standard ones". Guarantees kept for NPCFR(+) (predictive CFR converges for any bounded prediction), not for
  NOA(+). It does not warm start; it contrasts itself with Harris et al.'s online warm starting. — [Sychrovsky et al.,
  arXiv 2504.18917 (2025)](https://arxiv.org/html/2504.18917v1)
- **(2020) ReBeL policy-network warm start**: policy net output -> best-response instantaneous regrets x15 and average
  policy as 15 iterations; plotted in TEH, no number in the text; authors call B&S's method tuning-sensitive. —
  [ReBeL, NeurIPS 2020](https://arxiv.org/pdf/2007.13544)
- **(2018) Double Neural CFR** offers warm-starting its networks from tabular CFR output (otherwise random init). —
  [Li et al., arXiv 1812.10607](https://arxiv.org/pdf/1812.10607) (search snippet; not read in full)
- **(2020) Model-free neural CFR (ReCFR)** describes "Warm CFR" (cumulative regrets set to substitute regrets from a
  given strategy) and replaces cumulative regrets with recursive substitute values, with an O(1/sqrt(T)) rate. —
  [arXiv 2012.01870](https://arxiv.org/pdf/2012.01870) (search snippet; not read in full)
- **(2025) Warm-starting bias in deep MCCFR**: bounds the value error of a mixed warm-start strategy by the network's
  approximation error times the mixing weight. — [arXiv 2509.00923](https://arxiv.org/pdf/2509.00923) (search snippet)
- **(2024) Double oracle for extensive-form games** carries regrets between successive restricted games and reports
  warm starting helps "faster convergence significantly" in research games. — [arXiv 2411.00954](https://arxiv.org/pdf/2411.00954)
  (search snippet)
- **(Nov 2026) Amortised NE computation** (learned initializer + solver switching): 26-44 % lower exploitability AUC at
  200 operator calls on 3x3-5x5 normal-form games; no extensive-form or poker results. — [Sun et al., arXiv
  2611.38333](https://arxiv.org/abs/2611.38333)

### Inferences
- Harris's factor 10 does not carry over to Theta: OGD with eta = 0.01 is slow and its distance to the solution after
  m steps scales with the initial distance, so a good start is worth a lot; DCFR's regret-space dynamics with
  discounting forget the start quickly (section 2). The sorted-stacks result (last iterate of the previous game is
  best) is the closest analogue to Theta's "previous spot on the same flop" plan, and it says **order spots so that
  neighbours are close** (SPR or range changed a little) if transfer is tried.
- Meta-learned regret minimizers show their big gain against vanilla CFR, and almost none against CFR+ (50 vs 54).
  DCFR is at least as strong as CFR+, so the expected gain for Theta is small and the cost (training, 3x slower steps,
  out-of-distribution risk) is high. Not worth pursuing for label generation.
- A leaf-net-driven warm start (ReBeL style: the partially trained policy/leaf net predicts the strategy) is
  structurally possible in Theta's label loop, but it has the same magnitude/inertia problem as `Method::Strategy` and
  no published number to justify it.

### Gaps
- No 2023-2026 paper found that learns warm starts (strategies or regrets) for a tabular discounted CFR poker solver and
  reports iterations to a fixed exploitability target. ReBeL's warm-start effect is only in a figure.
- Several 2018-2025 neural-CFR items above are from search snippets, not full reads.

---

## 4. Practical evidence from poker tools (PioSOLVER, GTO Wizard)

### Takeaway
No public documentation was found describing PioSOLVER or GTO Wizard warm starting a solve from a previous spot's
solution, or any measured speedup from it.

### Cited Findings
- Searches for PioSOLVER warm start / resolve from a saved solution returned only general optimization software
  (Gurobi, FICO, SAS). — [search results, e.g. Gurobi warm start docs](https://docs.gurobi.com/projects/optimizer/en/13.0/features/warmstart.html)
  (irrelevant; cited to show the search came up empty)
- A search for GTO Wizard warm starting returned no GTO Wizard documentation on it; it surfaced a 2026 "GTO Wizard
  Benchmark" paper not about warm starting. — [arXiv 2603.23660](https://arxiv.org/pdf/2603.23660)

### Inferences
- Commercial tools appear not to advertise this; the published evidence base is academic plus Theta's own runs.

### Gaps
- PioSOLVER's docs and forum (piosolver.com) were not reached; any "solve from previous"-type feature there is
  unverified. GTO Wizard's internal methods are not public.

---

## 5. Why a warm start fails to save iterations to a fixed target, how to diagnose it, and a judgement for Theta

### Takeaway
At a loose 2 %-of-pot target, a cold DCFR solve gets there in few iterations, so the possible saving is about the size
of the 20-iteration check step; and the strategy-based recipe as implemented either carries no information (weight
1-3) or too much wrong-direction inertia (weight >= 5). Diagnose with per-iteration exploitability curves, the warm
start's own exploitability in the new spot, and regret norms against a cold solve's at the same clock. Most promising
cheap fix: write the warm strategy as positive regrets (RM reproduces it) scaled to a cold solve's regret size at clock
T0, T0 picked by B&S's curve-matching rule, no sums.

### Cited Findings
- B&S pick T from a short cold run's exploitability curve; the theoretical maximum T "would perform very poorly". —
  [Brown & Sandholm 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- B&S: performance differences between runs can come from "seemingly inconsequential differences that may change to
  which equilibrium CFR converges, or from which direction it converges." — [Brown & Sandholm 2016, footnote 2](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)
- Theta 2026-12-18: coarse-mapped starts were 24-30 % of the pot exploitable, which "cold reaches... in 10
  iterations"; check schedules make "iteration counts move in steps of up to 50"; DCFR's exploitability is not monotone
  (Ks7d2c4h cold: 0.42 % at 150, 0.50 % at 170, 0.31 % at 230); a cold solve with its clock starting at 3 needed 200
  instead of 240 iterations; on the compact flop "one check decides the count". — Theta results 2026-12-18
- Harris et al.: the benefit scales with the similarity (distance) of the games' equilibria; order matters (sorted
  stacks: previous last iterate best). — [Harris et al. 2023](https://arxiv.org/abs/2209.14110)

### Inferences: failure causes (ranked by how likely they explain Theta's null result)
1. **Ceiling too low at 2 %.** If a cold solve reaches 2 % in N iterations, the best possible warm start saves <= N,
   and B&S's rule caps the saving at g(sigma) = the cold iteration count matching the warm start's exploitability in
   the new spot. If N is 40-80 and checks come every 20, a 10-20 iteration saving is invisible or quantised away.
2. **The recipe gives no inertia toward sigma.** After `Method::Strategy`, regret matching plays the improvements over
   sigma, not sigma; sums (the only place sigma lives) are erased by gamma = 2; at `equivalent` 2 the first real
   iterate is close to a cold solve's second iterate. Expected effect: none (matches "weighted as 1-3 iterations it
   equals a cold solve").
3. **Different ranges/SPR = different equilibrium.** The previous spot's strategy may be several % of the pot
   exploitable in the new spot (as the coarse-tree starts were 24-30 %); then g(sigma) is ~10 iterations.
4. **Noise from non-monotone DCFR.** Changes of a few iterations move the target-crossing by whole bumps; single runs
   at a 20-iteration cadence cannot resolve a 10-20 % effect.

### Inferences: diagnostics to run (cheap, all with exact exploitability Theta already computes)
- Exploitability at iteration 0 of the warm start in the **new** spot (one best-response pass), and the cold
  iteration count where a cold solve first reaches that level: this is B&S's g(sigma), the maximum saving.
- Exploitability every iteration (or every 2) for the first ~100 iterations, warm vs cold, over 10+ spot pairs; report
  the median ratio of iterations to 2 %, 1 % and 0.5 %, not single runs. A spike in iterations 1-5 means too little
  inertia (overshoot, B&S's example); a slow, flat decline from a good start means too much.
- Regret magnitude per decision (e.g. sum of R+ over hands, divided by reach x pot) at clock T0 for warm vs a cold
  solve at iteration T0; warm much larger = over-weighted (the 5-40 case), much smaller = no inertia.
- The average-strategy weight held by the warm sums at the stop (should be ~(T0/T)^2: confirms sums are irrelevant).
- Distance between the previous and new spot's final strategies (reach-weighted L1 at the root and flop decisions):
  if large, no warm start can help; order spots so neighbours are closest (Harris's sorted case).

### Judgement for Theta (each with gain, cost, accuracy risk; the stop target is unchanged in all, so final accuracy
is the same as cold; the only risk is more iterations)
- **A. "Strategy as regrets", sized to a cold solve (recommended first experiment).** Skip the extra iteration: write
  the warm strategy (previous spot's average, mapped by hand) as positive regrets, R+(I,a) = c(I) x sigma(I,a), with
  c(I) = the regret size a cold solve holds at that decision at clock T0 (measure once per spot class; or the B&S
  scale lambda x pi_-i x pot x sqrt(|A| T0)); set the clock to T0 = g(sigma) from a stored cold curve; no sums. RM
  then plays sigma on iteration 1 with sensible inertia. Expected gain: a fraction of the cold iterations to 2 %,
  bounded by g(sigma); for close neighbours maybe 10-30 % of iterations, unproven. Cost: small (a variant in
  `warm.rs`, one BR pass, a stored curve). Accuracy risk: none to the answer; iteration risk if c is too large.
- **B. Keep regret transfer (Method::Regrets, weight ~0.3, no sums) for same-spot tree edits**, as Theta already
  measured (best variant 0.75-0.91x iterations on turns, 0.69x on one flop) but expect ~1.0x wall time on average.
- **C. Tighter test before abandoning**: 1-2-iteration check cadence for the experiment, 10+ neighbouring spot pairs,
  ordered by SPR/range closeness, targets 2 %, 1 %, 0.5 %. If g(sigma) at 2 % is under ~20 iterations, stop: there is
  nothing to gain at that target.
- **D. Learned warm starts (leaf-net or policy-net predictions, meta-learned regret minimizers): not recommended now.**
  Published gains are against vanilla CFR or OGD; against CFR+ the meta-learned gain was 50 vs 54 iterations; training
  cost is hours and out-of-distribution behaviour is bad. Low expected gain, high cost.
- **E. Predictive injection (PCFR+ with the previous spot's regrets as the prediction)**: theoretically safe
  (guarantees hold for any bounded prediction) but needs a PCFR+ kernel; only worth it if PCFR+ is adopted for other
  reasons.

### Gaps
- Theta's new leaf-net warm-start run (previous spot, same flop, 2 % target) was not available to read; its iteration
  counts, exploitability of the warm start in the new spot, and how ranges were mapped between spots (`transfer`
  refuses games whose hands or weights differ, so a different path must have been used) are unknown here.
- The expected-gain figure for option A is an estimate, not a measurement.
