# Fix the leaf-net targets before chasing solver speed

*Deep-research report, 2026-12-21. Synthesised from seven research notes in
[notes/](notes/).*

*Corrected 2026-12-21 against Theta's code: suit isomorphism on the GPU, Metal's math mode, off-tree bets in Play, lock
re-solves, rounding bits, showdown boundaries, the chip net's zero-sum step and the accuracy convention were listed as
missing or to check, but Theta already had them.*

**Bottom line.** The biggest gain in the literature for Theta is in the leaf nets, not the CFR kernel. Theta's tournament
leaf net is limited mainly by noisy targets, not by labels that aren't solved deeply enough. One flop's value for a hand
class swings by about 0.24 pot around the class's average over all flops. That noise is far larger than the 2 %-of-pot
stopping tolerance, so solving each label harder buys little. DeepStack had the same problem and fixed it with a known
pattern: train a flop-aware net, then average it over flops to get the preflop leaf value. A cheaper version of the same
fix is to label every spot on several flops instead of one, and it can be tested now.

On the solver side, Theta already uses, or goes beyond, every speed technique the open and commercial solvers publish:
vectorised DCFR, 16-bit storage with stochastic rounding (GTOpen hit the same rounding bug independently and made the
same fix), 8-bit river regrets, and fast multiway showdown kernels. What is left:

- extend suit isomorphism to the CubeCL kernel; the Metal kernels have had it since 2026-12-20 (paired flops 1.36–1.80×,
  trips 2.67–3.96× faster);
- use compensated sums in GPU showdowns, so the GPU stays in step with the CPU;
- add safe turn re-solving in Play (a 2026 paper makes the safe method about as good as the unsafe one);
- optionally, an approximate mode that merges near-equivalent rivers. It could cut river work 2–3.7× on rainbow-ish
  turns, but it is not lossless, so it must not touch exact solves.

Three things look unpromising:

- **Warm starts at the current targets.** DCFR forgets them by design.
- **Learned or meta-learned starting points.** Against a CFR+-class solver they gained 50 vs 54 iterations.
- **Rising precision.** At most about 10 %, and no memory saving.

A ranked list of 14 experiments is at the end.

**How to read the labels.** Every claim is tagged:

- **[Published]**: a paper or preprint, with the games it was tested on.
- **[Vendor]**: what a solver's maker says about its own product, not measured by anyone else.
- **[Theta]**: Theta's own measurements, from `theta/` docs and results.
- **[Inference]**: the researchers' or my reasoning, not measured anywhere.

In the tables, "Gain" is the expected effect on Theta, "Cost" is the engineering effort, and "Risk" is the risk to the
answer's accuracy. Accuracy rules throughout: no early stopping, and the same exploitability target. Any idea that
changes the answer (merging rivers, QRE) is marked as such.

---

## 1. Value nets: Theta's targets are noisy, and averaging over flops is the proven fix

### What the leading systems do

All published poker value nets fall into two families **[Published]**:

- **Random-spot generators.** DeepStack and Supremus sample a pot size, a board and two ranges from a hand-built
  distribution meant to cover the whole space. They label each spot with a fairly deep solve: 1,000 CFR+ iterations in
  DeepStack, 4,000 DCFR+ in Supremus. Each street's net is trained with the next street's net at its leaves. Data sizes:
  - DeepStack: 10 M turn, 1 M flop and 10 M preflop-auxiliary spots.
  - Supremus: 50 M river, 20 M turn, 5 M flop and 10 M auxiliary spots.

  Sources: [DeepStack](https://arxiv.org/abs/1701.01724), [Supremus](https://arxiv.org/abs/2007.10442).
- **Self-play generators.** ReBeL and Student of Games label the spots their own search actually reaches. ReBeL reports
  that a value net trained on random beliefs "fails to learn anything valuable" ([ReBeL](https://arxiv.org/abs/2007.13544)).
  Student of Games also labels the spots its labelling solves reach, but caps those at 10–20 % of the data so they don't
  crowd out the rest ([SoG](https://arxiv.org/abs/2112.03178)).

### The pattern that fits Theta best: DeepStack's auxiliary preflop net

DeepStack's preflop leaf value was made in two steps **[Published]**:

1. Train a flop net that knows the board.
2. Label preflop leaves by "enumerating all 22,100 possible flops and averaging the counterfactual values from the flop
   network's output". The resulting auxiliary net reached a held-out error of 0.000055 Huber (in pot units).

Source: [DeepStack](https://arxiv.org/abs/1701.01724).

This is exactly the quantity Theta's leaf net predicts: the average value over flops.

### Why Theta's labels are noisy

Theta labels each spot on one flop. One flop's value of a class varies by about 0.24 pot **[Theta]**
([docs/reference/leafnet.md](../../../docs/reference/leafnet.md)). That explains why the held-out single-flop error sits at 0.22–0.27 pot and does not
fall with more data: most of it is the flop draw, and no net can predict it without seeing the flop. The error that
matters is the error against the multi-flop truth **[Theta]**:

| Test set | Whole range | Single class |
|---|---|---|
| FGS-exact | 2.5 % | 5.5 % |
| Fresh FGS ends | 3.7 % | 6.0 % |
| Fresh ICM spots | 3.6 % | 4.6 % |

All figures are % of the pot's prize-money swing. Satellites are the weak case, at about 6.4 % against 2.5 % for final
tables.

**[Inference]** Deeper "teacher" labels per flop will not move these numbers much, because they make each label more
accurate but do nothing about which flop was drawn. Two ways to remove the flop noise:

- **Cheap: several flops per spot.** Label each spot on K stratified flops instead of one. The noise falls roughly as
  1/K for the same per-flop solve cost.
- **Structural: DeepStack's pattern.** Train a per-flop net with board-texture inputs. Then label the preflop targets by
  averaging it over Theta's 44 weighted flop classes.

### Validation: what the theory says matters at the preflop root

**[Published]**

- Every theory bound makes preflop-root exploitability grow linearly with the leaf error: DeepStack's k₁ε, ReBeL's δC₁,
  and Student of Games' (5D+2)Fε.
- Kovařík et al. measured, over 100 training runs, that exploitability is "roughly linearly dependent on the value
  network's quality" ([Kovařík et al.](https://arxiv.org/abs/1906.06412)). Their games were Goofspiel, Oshi-Zumo and
  Leduc; there is no hold'em equivalent.
- ReBeL warns that during a solve the net is queried at the ranges of each iteration, so it "may need to be accurate
  over the entire domain", not only at equilibrium ranges ([ReBeL](https://arxiv.org/abs/2007.13544)).

**[Inference]**

- **Gate on bias, not noise.** A preflop decision compares the EV of whole ranges, so a systematic offset in a range's
  average leaf value moves frequencies. Zero-mean noise per class mostly averages out. Theta's headline gate should be
  the signed whole-range bias per end-player (net minus truth), split IP/OOP and covering/covered.
- **Include early-round ranges.** Theta's Monte Carlo preflop solver queries leaf values at early-round ranges that are
  far from the final ones. Training data should include them.

### Findings table

| Finding | Source and games | Applies to Theta? | Gain | Cost | Risk |
|---|---|---|---|---|---|
| Average a flop-aware net over all flops to get preflop leaf targets | DeepStack 2017, HUNL **[Published]** | Yes. It is the same target. | Large **[Inference]**: removes the 0.24-pot noise from targets | Moderate: a second net plus an averaging pass | Low. The flop net's own bias carries over, so check against the exact 44-flop truth. |
| K stratified flops per spot at the same budget | **[Inference]** from the above | Yes | Medium–large; noise falls about 1/K | Low: a generator setting | None |
| Label the spots real solves query, mixed with random coverage | ReBeL, SoG; HUNL, Liar's Dice, chess, Go **[Published]** | Yes. Harvest heads-up ends from `nash` runs, early rounds included, mixed about 70/30 with random spots. | Medium, mostly on satellites and bubbles | Low: the ends are already computed | Narrower coverage if the random share is dropped |
| Huber loss (MSE "did worse" in ReBeL) | ReBeL, DeepStack, Kovařík **[Published]** | Yes. It could replace dropping outliers with `LEAFNET_TOUR_LIMIT`. | Small–medium on satellites | Trivial ablation | Low |
| Output constraints: a zero-sum layer (DeepStack); GTOpen's net totals came out 0.1–1.8 % pot too high because nothing tied them to the pot | DeepStack **[Published]**; GTOpen docs **[Vendor]** (`GTOpen/docs/technical_reference.md`) | Chip net: Theta already corrects each end to zero-sum when it applies the net, so only a layer inside the net is left to try. Tournament net: a separate head for the total prize loss, the 20–30 % of the swing Theta measured **[Inference]**. | Removes systematic bias | Small | Low |
| Encodings without bucketing cut error 2× at 300k samples | Hopner & Loza Mencía 2018, HUNL turn endgames **[Published]** ([arXiv 1807.00900](https://arxiv.org/abs/1807.00900)) | Partly. Theta's per-class rows are already unbucketed. Add range-shape features: polarisation (equity quantiles) and nut share above 80 % equity. | Medium on capped and polarised ranges such as 3-bet pots | Small | Overfitting at about 1k spots |
| Ensemble disagreement as uncertainty, for active learning and a runtime fallback to an exact solve | Standard ML; no poker paper **[Inference]** | Yes. Theta already averages 5 nets. | Medium on rare kinds | Trivial compute | Low, if the held-out set stays random |
| Don't build net on net | ReBeL notes that solving to the end "reduces the potential for propagation of errors" **[Published]** | Theta has only one learned level. Keep it that way. | Avoids compounding errors | None | n/a |
| Multi-valued leaves (4 opponent continuations) instead of one value | Modicum 2018: −10 ± 8 → +6 ± 5 mbb/g vs Baby Tartanian8 **[Published]** ([arXiv 1805.08195](https://arxiv.org/abs/1805.08195)) | Only as a robustness check for 3-way leaves. Heads-up, Theta's values depend on both ranges, so one value is sound. | Unknown | Moderate | n/a |

### Where Theta stands against the published numbers

**[Inference, using a conversion the notes derived: RMS error ≈ √(2·Huber)]**

- DeepStack's flop net was about 0.26 pot RMS per hand; Supremus was about 0.15. Theta's single-flop 0.22–0.27 pot is
  in the same band, but Theta's net does not see the flop, so the numbers are not directly comparable.
- No paper reports flop-averaged leaf error against ground truth. Theta's 2.5–3.7 % has no published comparator.
- There is no published work at all on learned ICM or FGS leaf values, or on 3-player value nets. Theta's tournament
  net is ahead of the literature, so there is nothing to copy there.

---

## 2. Multiway: there is no Nash guarantee, so state each player's error, and Theta's measure is already the strictest

**[Published]** No algorithm has a Nash guarantee in 3+ player poker:

- Pluribus says its techniques are not guaranteed to converge outside two-player zero-sum games, and it reported win
  rates, not exploitability ([Pluribus](https://par.nsf.gov/servlets/purl/10119653)).
- The only structural guarantee for CFR in multiplayer games: it puts no weight, in the limit, on iteratively strictly
  dominated actions ([Gibson thesis](https://www.cs.ualberta.ca/~games/poker/publications/gibson.phd.pdf)).
- Plain CFR with behavioural strategies can fail to reach even a coarse correlated equilibrium (CCE). Celli et al. 2019
  showed this on 3-player Kuhn and Leduc ([arXiv 1910.06228](https://arxiv.org/pdf/1910.06228)).
- Even an approximate CCE is hard in the worst case ([Peng & Rubinstein 2024](https://arxiv.org/pdf/2406.02357v1)).

So the measure the field uses is each player's best-response gain δᵢ: how much that player could win by deviating
alone. That is what Theta already computes, exactly, for all three players.

### What the vendors report

**[Vendor]** GTO Wizard is the only vendor that publishes 3-way accuracy
([3-way benchmarks](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/)). Its approach: neural networks value
the later streets, it solves one street at a time, and it targets a quantal response equilibrium (QRE) "very close to
Nash". QRE is a smoothed equilibrium in which each mistake's probability shrinks with its cost.

Its numbers:

- **River:** under 0.1 % of the pot in about 2 s (exact river solve).
- **Turn:** mean EV loss 0.20 % of the pot, worst 0.44 %, over 175 SRP spots. The launch post says 0.24 % ± 0.08 % for
  apparently the same benchmark.
- **How the turn is measured:** lock one player's strategy, let the other two best-respond, and average the three
  players' losses.
- **Tree size:** a third player makes the tree "usually ≥8×" bigger, and street-by-street solving cuts a 7.5 M-node
  flop tree to 259 nodes.

Other tools:

- PioSOLVER: no verified 3-way support.
- MonkerSolver: buckets hands; no published accuracy.
- GTOpen: prices multiway preflop leaves as showdown equity with no postflop play.

**[Theta]** Theta's full-tree 3-way solves already reach GTO Wizard's accuracy band: 0.26–0.29 % of the pot on 3-way
rivers at 250 iterations, and 0.195 % on a monotone flop at 100 iterations ([docs/reference/multiway.md](../../../docs/reference/multiway.md)).
**[Inference]** The gap to GTO Wizard is time (minutes against seconds), not accuracy. Closing it is what the 3-player
leaf net is for.

### Findings table

| Finding | Source and games | Applies? | Gain | Cost | Risk |
|---|---|---|---|---|---|
| A post-hoc safety certificate for multiplayer re-solving: the rise in each player's gap is bounded by four terms. One term is zero in constant-sum games (any rake-free poker). | Li & Huang, Nov 2026; 3-player Leduc and Kuhn with up to 6 players. Unguarded re-solves broke tolerance in 12–100 % of updates; the certificate caught all of them. **[Published]** ([arXiv 2611.25981](https://arxiv.org/abs/2611.25981v1)) | Yes, for any depth-limited 3-way solve or re-solve. The extra term is nonzero under ICM or rake but computable **[Inference]**. | A stated-error guarantee no vendor claims | About one best-response pass per opponent | None: it is a check |
| Report max δᵢ, sum (NashConv) and mean | Standard **[Inference]** | Yes. GTO Wizard averages, so Theta's max looks worse at the same quality unless both are shown. | Fair comparisons | Trivial | None |
| Fix the doc sentence "average strategies converge to a CCE" | Celli et al. 2019 **[Published]** | Yes. The time-averaged joint play approaches the CCE set; the per-player average strategies carry no guarantee. | Correctness of claims | Trivial | None |
| 3-way leaf net as a learned correction on exact class-triple equity | GTOpen's heads-up "balanced + correction" shape; GTOpen's `three_way_table_v1` **[Vendor]** | Yes, for multiway preflop pots | Large where 3-way pots matter | High: data, three-range inputs | Medium: there is no unique equilibrium |
| Pruning under learned leaves produces false best-response gains | GTOpen turned it off **[Vendor]** | Watch for it if 3-way pruning is added | Avoids a bug | n/a | n/a |
| QRE (smoothed) target | GTO Wizard **[Vendor]** | Optional only. It changes the answer, so it breaks the "same target" rule unless the temperature floor is reported. | Picks a stable strategy where many are nearly equal; smoother 3-way labels | Moderate: a regularised kernel | QRE ≠ Nash |
| Coalition / team reductions | CFR-Jr **[Published]** | No: a different solution concept | n/a | n/a | n/a |

**[Inference] 3-way labels.** Multiway equilibria are not unique, so labels from different solver settings can encode
different equilibria. Label all 3-way data with one fixed solver configuration and seed, and validate the 3-way net at
the preflop root, not only by per-class error.

**[Inference] GPU 3-way kernels.** GTOpen's CUDA 3-way ICM kernel shows the inclusion-exclusion showdown works on GPUs.
Theta must keep f64 or compensated sums there, because the subtractions cancel (see §6).

---

## 3. Safe re-solving: one 2026 change makes the safe method as good as the unsafe one

**How re-solving works.** When Theta re-solves a turn subtree inside a flop solution, the opponent's per-hand values at
the turn root (taken from the flop solve) are the constraint that keeps the new strategy safe. A "gadget" lets the
opponent either enter the re-solved subtree or take that old value instead.

### The methods

**[Published]**:

- **Resolve and Maxmargin** gadgets guarantee the result is no more exploitable than the original solve.
- **Reach** variants also credit the opponent's earlier mistakes ("gifts").
- **Unsafe re-solving** fixes both ranges from the original solve. It has no guarantee.

Sources: [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955); DeepStack and Student of Games use the
Resolve-style gadget.

### Measured exploitability

On abstracted Texas Hold'em games, in mbb/h **[Published]**, from
[Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955):

| Method | Large-flop game, 30k buckets | Turn game, 20k buckets |
|---|---|---|
| Original solve (the "trunk") | 41.4 | 345.5 |
| Unsafe | **396.8** (blew up) | 79.3 |
| Resolve | 23.1 | 251.8 |
| Maxmargin | 19.5 | 234.4 |
| Reach-Estimate + Distributional | 8.8 | 70.7 |

Unsafe is usually best but can blow up. Safe methods gain only 1.3–3×.

### The 2026 refinement

Kubíček, Lisý & Sandholm (IJCAI 2026) **[Published]** ([arXiv 2601.17131](https://arxiv.org/html/2601.17131v1)):

- Different equilibria of the same gadget game differ widely in real exploitability.
- Adding small trembles with a blueprint prior, only at the opponent's enter/terminate choices, cuts exploitability by
  more than 50 %.
- Resolve with the prior is "comparable to unsafe" while staying safe.
- In CFR this is a small change at those choices only.
- Tested on Goofspiel, Leduc and Liar's Dice. No HUNL.

### Where Theta stands

**[Theta]** ([docs/research/methods_2026-12-15.md](../../../docs/research/methods_2026-12-15.md)):

- Play's river gadgets already take exploitability from 2.4–7.3 % of the pot down to 0.04–0.11 %.
- "Turn re-solving is unsafe" today.
- Off-tree flop and river bets already get a safe re-solve ([docs/reference/play.md](../../../docs/reference/play.md)).
- The 2026 refinement was tried only partly (an approximate version is the `resolve: "refined"` option), on subgames too small to tell the gadgets apart.

### Findings table

| Finding | Applies? | Gain | Cost | Risk |
|---|---|---|---|---|
| Resolve plus a blueprint prior (the 2026 trembles) for the turn in Play | Yes. Theta already holds the opponent's per-hand turn-root values from the depth-limited flop solve **[Inference]**. | Turn re-solves become safe at roughly unsafe-level strength | Small: one node type in DCFR | None. It is safe by construction; measure it with exact best response on small turns. |
| Reach (gifts) on top | Yes. Humans in Play make flop mistakes, so gifts are large **[Inference]**. | Medium in Play | Small | Low; the gifts must be split between subgames |
| Nested re-solving for off-tree bets: 1,465 mbb/h with action translation vs 119–150 with re-solving **[Published]** | Already in Play for flop and river bets, with the resolve gadget from the node after the bet. Still open: the turn (it re-solves the street unsafely), and the "expensive" variant (re-solve from the node before the bet). | Large against off-tree bets | Small–medium | None |
| Adding sizes inside a gadget re-solve is safe; it is relative to the parent solve's values | Yes, for N5 study edits. Report it as "best given the flop is fixed" next to a full re-solve **[Inference]**. | Fast study edits with a bound | Small | Labelling only |
| Node locks are exploitation, not safety (safe-exploitation literature: [Ge et al. 2024](https://personal.ntu.edu.sg/boan/papers/ICML24_Subgame.pdf)) | Label lock re-solves "exploitative", never "safe" | Honest UI | Trivial | None |
| Commercial tools: Pio's `solve_partial` / `rebuild_tree` make no safety claim ([Pio UPI](https://www.piosolver.com/docs/upi/commands)); GTO Wizard publishes no method **[Vendor]** | "Safe and measured" is a selling point for Theta | n/a | n/a | n/a |

**[Inference]** The 2017 tables mix two effects: re-solving itself and removing card abstraction inside the subgame.
Theta's flop is solved without card abstraction, so expect smaller differences between methods. The value is largest
exactly when the human deviates on the flop or bets an off-tree size.

**Test matrix for the turn in Play:** Unsafe, Resolve, Maxmargin, Resolve + prior, and Reach-Resolve, judged by exact
best response on small turns and by E6's local best response (LBR) and AIVAT variance-reduced results.

---

## 4. Warm starts: DCFR forgets them, and Theta's recipe has the wrong scale

### What the literature says

**[Published]**:

- **The original method (Brown & Sandholm, AAAI 2016).** Rebuild regrets sized to CFR's regret bound, which grows like
  √T. Pick the starting clock T by matching the warm strategy's exploitability to a cold solve's curve. The guarantee:
  the solve is never worse than a cold solve.

  Measured gains are only coarse-abstraction-to-full-game in limit Flop Hold'em. Warm starting from CFR's own average
  showed "almost no performance difference" ([B&S 2016](https://cdn.aaai.org/ojs/10056/10056-13-13584-1-2-20201228.pdf)).
- **Regret transfer.** With weight 0.125 it gave a head start worth about 125,000 iterations in Leduc. Weight 1 "was
  worse than starting from scratch in the long run" ([B&S 2014](https://object.cloud.sdsc.edu/v1/AUTH_da4962d3368042ac8337e2dfdd3e7bf3/ml-papers-txt/AAAI/2014/regret_transfer_and_parameter_optimization__a70e1dad.txt)).
- **Meta-learning across similar games** (Harris et al., ICLR 2023). Up to 10× on Libratus river endgames with varied
  stacks, but against fixed-step gradient descent, a slow algorithm that depends heavily on where it starts. When
  stacks were sorted, starting from the previous game's last iterate was best
  ([arXiv 2209.14110](https://arxiv.org/abs/2209.14110)).
- **Meta-learned regret minimizers** (2025). Neural predictive CFR+ needed 50 iterations vs CFR+'s 54 to reach 0.05 on
  NLHE river subgames. Each step was 3× slower, and performance fell off badly outside the training distribution
  ([arXiv 2504.18917](https://arxiv.org/html/2504.18917v1)).
- **Commercial tools.** No commercial tool documents warm starts. GTOpen restarts the average strategy whenever the game
  changes, because DCFR's t² weighting otherwise stalls warm-started sweeps **[Vendor]**.

### Why Theta's attempts saved nothing

**[Theta]** ([results/warm_start_2026-12-18/README.md](../../../results/warm_start_2026-12-18/README.md)):

- **Strategy warm start weighted as 5–40 iterations:** 280–2,380 iterations to 0.3 %, far worse than cold.
- **Weighted as 1–3 iterations:** equal to a cold solve.
- **Regret transfer at weight 0.3:** 0.75–0.91× the iterations, but 1.03× the median wall time.
- **Same-tree edit:** a solved turn with one size added still needed 200 of a cold solve's 240 iterations.
- **The newer test:** previous spot on the same flop as the starting point, 2 % target: no savings.

### Why that happens, from DCFR's own discount schedule

**[Inference]**, arithmetic on DCFR(1.5, 0, 2):

- **Strategy sums:** warm sums keep (T₀/T)² of their weight. That is nearly nothing at the end of a solve, so copying
  them is pointless.
- **Negative regrets** halve every iteration and are gone in about 10. That erases a best-response-style warm start.
- **Positive regrets** keep 25–65 % of their size. Only this channel carries information forward.
- **Theta's `Method::Strategy`** scales regrets as T × one iteration's regret, which is linear in T, while B&S scale with
  √T. At T ≥ 5 that is too much pull toward the wrong strategy.
- **The first warm iteration does not replay the warm strategy.** Regret matching on the warm strategy's own regrets
  plays the actions that beat it, so the first real iterate is not the warm strategy.
- **The 2 % target leaves little to save.** A cold solve reaches it in few iterations, and with a check every 20
  iterations a 10–20 iteration saving can disappear between checks.

### Findings table

| Option | Gain | Cost | Risk |
|---|---|---|---|
| A. "Strategy as positive regrets": write the warm strategy so regret matching replays it, size the regrets to a cold solve's at clock T₀, set T₀ by B&S curve-matching, copy no sums | Maybe 10–30 % fewer iterations for close neighbouring spots; unproven **[Inference]** | Small: a variant in `warm.rs`, one best-response pass, a stored curve | None to the answer; only iterations are at risk |
| B. Keep regret transfer (weight about 0.3, no sums) for same-tree edits | About 1.0× wall time **[Theta]** | None | None |
| C. Diagnose first: the warm start's own exploitability in the new spot, a check every 1–2 iterations, 10+ spot pairs ordered by closeness, targets 2 / 1 / 0.5 % | Decides A | Small | None |
| D. Learned or meta-learned warm starts | Small (50 vs 54 iterations) | High | Breaks outside the training distribution |
| E. Previous spot's regrets as the prediction in predictive CFR+ (PCFR+) | Unknown; it keeps its guarantees for any bounded prediction | Needs a PCFR+ kernel | None |

**Stop rule:** if the warm start's exploitability in the new spot equals where a cold solve is after fewer than about 20
iterations, there is nothing to gain at 2 %.

---

## 5. Game reduction: exact "equivalent rivers" almost never happen; near-equivalent ones are common

### Is the idea already known?

**[Published]** The general form is known. Gilpin & Sandholm's GameShrink (2007) merges chance outcomes whose subtrees
are isomorphic, and an equilibrium of the merged game is an equilibrium of the original. On Rhode Island Hold'em it
shrank the LP from 91 M to 1.2 M rows ([Sandholm lecture](https://www.cs.cmu.edu/~sandholm/cs15-888F25/Lecture_10_practical_game_abstraction.pdf);
[Gilpin](https://www.cs.cmu.edu/~gilpin/gsi.html); search snippets only, the PDF timed out).

In full hold'em, though, lossless merging comes down to suit isomorphism. Fu et al. count 2.4 billion lossless river
classes, against 20,687 for a lossy abstraction ([arXiv 2403.11486](https://arxiv.org/html/2403.11486v3)). For
bounded-loss merging there are bounds: Kroer & Sandholm ([arXiv 1409.3302](https://arxiv.org/abs/1409.3302); NeurIPS
2018) give reach-weighted payoff error plus chance-probability error.

### What solvers do

No solver merges beyond suit isomorphism **[Vendor / local code]**:

- postflop-solver, GTOpen and TexasSolver use suit isomorphism only.
- Pio's 2015 docs set turn isomorphism off by default
  ([UPI doc](https://cdn.shopify.com/s/files/1/0769/9693/files/UPI-documentation_a376d6ff-e8ef-4b92-992e-5ea129b0fe7d.pdf)).
- Theta already handles paired and trips boards and shares river tree structure. Its iso rule needs equal board ranks
  in the swapped suits, so a rainbow turn such as Kh7d2c5s merges nothing.

### Why exact merges fail, and where near-merges come from

**[Inference]** Two river ranks R ≠ R′ can only be interchangeable if no combo with reach holds either rank and both
play the same role in straights. On K-7-2-5, a 3 completes A4 and 46 while a 4 completes A3 and 36. Turn strategies also
treat the hands differently, so the arriving ranges differ. In practice the condition is never met.

Rivers of the same rank in a suit that cannot make a flush are a different story. That means a suit with at most one
card on the turn board. They differ only through:

- which combos the river card blocks;
- suit-swapped combos that land on a board card;
- backdoor-flush-dependent reach from earlier streets.

Those are exactly Kroer–Sandholm's error terms.

### How often it applies

**[Inference]** Counting over uniform deals:

- About 10.6 % of turns are rainbow. On those, 48 rivers become about 13 groups (3.7×).
- On the most common texture, one suit with two cards and two suits with one card, about 48 rivers become about 24 (2×).
- Suit isomorphism gives nothing on these boards today.

Since `rivers.rs` notes 1.45 GB of river metadata on Ks7d2c, the potential saving is real.

### Findings table

| Option | Gain | Cost | Risk |
|---|---|---|---|
| Measure first: an instrumented solve comparing converged river strategies, and best-response error, across same-rank flush-irrelevant rivers | Decides everything below | Small | None |
| Opt-in "fast/approximate" merge, gated by a per-line ε computed from current reaches | 2–3.7× less river work on matching boards | Medium: relabelling maps and handling the dead twins | **Not lossless.** The error concentrates on blocker-sensitive bluff-catchers and bluffs, which are exactly what users study. Never for exact solves. |
| Use the merge in leaf-net data generation | About 2–3.7× more river data per CPU hour | Medium | Small extra label noise. The label noise is already dominated by the 0.24-pot flop noise (§1). |
| Exact sub-case: boards where suit iso fails only because of range asymmetry or dead twins with zero reach | Unknown frequency | Small: check ε = 0 | None |
| Solve one river and start its twin from that strategy | Exact | Cheap | §4 suggests DCFR forgets it, so expect little |
| **Suit isomorphism on the GPU**: done in Theta's Metal and wgpu kernels (2026-12-20); CubeCL, exact bunching and CPU+GPU runs still expand the reduced tree, as GTOpen does | Paired flop 1.36× (breadth-first kernel) and 1.80× (subtree kernel), trips flop 2.67× and 3.96×, two-tone turn 1.04–1.38×; GPU memory 817 → 515 MB (paired) and 847 → 271 MB (trips), breadth-first. On the CPU: 1.57× paired, 3.10× trips **[Theta]** ([results/gtopen_port_2026-12-20/README.md](../../../results/gtopen_port_2026-12-20/README.md)) | CubeCL: a port of the same reads | Low with differential tests |

---

## 6. Precision: Theta is ahead; the remaining work is compensated sums on the GPU

### Quantised storage

**[Published / Vendor]** postflop-solver stores 16-bit integers with an f32 scale and rounds to nearest. GTOpen does the
same but switched to reproducible stochastic rounding after compressed DCFR stalled at 3.54 % of the pot on a deep-SPR
AdAc9h game. Two fixes together brought it to 0.683 % at iteration 200: the rounding change and a zero-reach averaging
bug. They were not measured separately (`GTOpen/docs/postflop_convergence.md`).

**[Theta]** Theta found the same failure independently ([results/sr16_default_2026-12-20/README.md](../../../results/sr16_default_2026-12-20/README.md)):

- Nearest-rounded 16-bit strategy sums stalled at 0.058–0.073 % of the pot.
- With stochastic rounding (SR), they end at 0.0092 % (turn) and 0.0146 % (flop), against f32's 0.0190 % and 0.0140 %.
- SR costs 10–15 % per iteration.
- Theta's 8-bit compact river regrets have no published precedent.

**[Published] Why SR works:**

- SR is unbiased, so error in a sum grows like √n·u instead of n·u, and small additions are never lost.
  ([Connolly, Higham, Mary](https://eprints.maths.manchester.ac.uk/2763); [Croci et al. 2022](https://www-pequan.lip6.fr/~tmary/doc/surveySR.pdf)).
- SR with few random bits is biased ([El Arar et al. 2024](https://arxiv.org/abs/2408.03069)).
- Unbiased noise keeps no-regret guarantees ([Farina, Kroer, Sandholm 2020](https://proceedings.mlr.press/v119/farina20a.html)).

### Rising precision (low bits early, more later)

**[Published]** It works when the low-precision error shrinks at least as fast as the method converges
([Schmidt et al. 2011](https://arxiv.org/pdf/1109.2415.pdf); [MLWeaving](https://arxiv.org/pdf/1903.03404)).

**[Inference]**

- Under DCFR the first fraction f of iterations carries only about f³ of the final average. That makes "8-bit until
  about 1 % of the pot, then 16-bit SR" nearly free in accuracy.
- The gain is at most about 10 % of wall time on memory-bound trees, and nothing on trees that fit in cache.
- It saves no memory capacity unless the arena is reallocated at the switch.
- A final step up to 32-bit is pointless: SR-16 already matches f32.

### GPU sums

**[Published / Vendor]**

- Pairs of f32 values ("float-float", built from TwoSum) give about 14 decimal digits at f32 speed. TwoSum costs about
  6 operations; Fast2Sum costs 3 when the magnitudes are ordered.
  ([NVIDIA fpmp](https://nvidia.github.io/cccl/unstable/libcudacxx/extended_api/fp/fpmp.html); [cuEST](https://docs.nvidia.com/cuda/cuest/scalar_emulation.html)).
- Apple GPUs have no fp64 ([Apple forums](https://developer.apple.com/forums/thread/718737)).
- Metal's fast-math mode may reorder the arithmetic and delete the compensation, so safe math must be set explicitly (Theta's Metal kernels already do)
  ([MTLCompileOptions.mathMode](https://developer.apple.com/documentation/metal/mtlcompileoptions/mathmode.md)).
- Published GPU CFR runs in f32 and never checks it against f64 ([Kim 2024](https://arxiv.org/html/2408.14778v5)).
  Theta's finding that f32 showdown sums lead some spots to a different near-equilibrium is new.

### Findings table

| Item | Gain | Cost | Risk |
|---|---|---|---|
| Compensated GPU showdown sums: try Fast2Sum or Kahan first, TwoSum if the magnitude order can't be guaranteed. Theta's Metal kernels already compile with fast math off; add a test that fails if the compensation term is always zero. | GPU agrees with CPU f64. It costs a few % of kernel time **[Inference]**. | Small–medium | Removes a known accuracy bug |
| Check the dither's effective random bits (≥16–24) | Met by design: Theta draws 24 bits per 16-bit entry, 19 or more in the 8-bit format | None | None |
| Audit GTOpen's bug class: skipping zero-opponent-reach branches also skipped the player's own averaging and discounts (in `low_memory`, compact and GPU pruning) | Correctness | Hours | None |
| Rising precision, 8 → 16 at a measured exploitability trigger | ≤10 % | Medium | Low; accuracy is always measured on the final 16-bit state |
| Error-feedback rounding for last-iterate compact mode (keep the rounding residual) | Fewer spikes | Costs memory, which defeats the point of 8 bits | Low; only if the spike guard fires often |

---

## 7. Commercial and open solvers: no hidden CFR trick, but three things worth copying

### Benchmarks and claims

**[Vendor]**

- **PioSOLVER 3.10 "V4"** (Jul 2026): 1.5–2× faster on average, more so on bigger trees and tighter targets. The
  algorithm is not disclosed. It comes in `v4_small` (more CPU work) and `v4_large` (2× memory, less CPU) versions; Pio
  asks users to benchmark which is faster on their machine and notes that 16+ core machines are RAM-bandwidth-bound
  ([Pio blog](https://piosolver.com/blog/2026-07-01-new-alg/)).
- **GTO Wizard AI's speed is architectural, not a faster CFR:**
  - it does not solve later streets; neural networks give their values, and rivers are solved exactly;
  - its flop "Nash distance" went 0.21 % → 0.165 % → 0.12 % after the April 2025 switch to QRE;
  - it validates by locking its flop strategy into a traditional full-tree solver
  ([GTOW benchmarks](https://blog.gtowizard.com/gto-wizard-ai-benchmarks/)).
- **Dynamic Sizing:** greedily remove the bet size that adds least value and re-solve. On rivers, 1 dynamic size loses
  about 0.05 % of the pot against the best single size ([GTOW](https://blog.gtowizard.com/dynamic-sizing-a-gto-breakthrough/)).
- **ART/GTO** (Dec 2026, RTX 4070 SUPER, run by ART/GTO itself, configs downloadable). Target: 0.05 % of the pot
  averaged per player, which equals 0.1 % summed.

  | Spot | ART/GTO time |
  |---|---|
  | SRP flops | 20–50 s |
  | 3-bet pots | 7–8 s |
  | 4-bet pots | about 0.6 s |

  ART/GTO uses about 2.5 GB VRAM on an SRP. By median time it is 4.9× faster than TexasSolver GPU and 6.6× faster than
  GTOpen, whose SRPs did not fit in 12 GB ([ART/GTO](https://artgto.com/benchmarks/)).
- **GTOpen's automated GPU tuning pass:**
  - Kept: specialised kernels for common action counts, CUDA graphs, launch sizes that adapt between 256 and 64 threads,
    and precomputed showdown boundaries. Results: −8 % time to 0.3 % on flops, −34 to −41 % per preflop iteration.
  - Rejected: shared terminal uniforms and explicit loop unrolling.

  Source: `GTOpen/research/autoresearch/gpu-pass.md`.
- **postflop-solver:** DCFR with γ = 3 plus a reset of the strategy sums at powers of 4. Theta already has this as
  `dcfr-pf`.
- **No independent head-to-head benchmark exists.** The old wasm-postflop table was run by its own author
  ([wasm-postflop](https://github.com/b-inary/wasm-postflop)).

### Findings table

| Item | Applies? | Gain | Cost | Risk |
|---|---|---|---|---|
| A "store vs recompute" knob tuned per machine (like Pio V4's small/large): cache or recompute showdown intermediates and per-node values | Yes. M3 Pro bandwidth is 150 GB/s. | Unknown; Pio claims part of its 1.5–2× | Medium | None if the answer doesn't change |
| GTOpen GPU-pass ideas: action-count specialisation, adaptive launch sizes. Precomputed showdown boundaries are already in Theta's kernels. | Yes, for Metal/CubeCL | 5–10 % for the whole pass **[Inference]**; less for what is left | Small each | None |
| Suit isomorphism on the GPU | Done on Metal and wgpu; CubeCL open (§5) | 1.36–3.96× on paired and trips flops, measured | Small: a port | Low |
| Run ART/GTO's 8 spots, normalised to "0.05 % averaged" | Yes | The first citable public comparison | About a day | None |
| Always state the % pot convention (sum vs average) next to comparisons. Theta's heads-up figure is the average of the two players' gains, as its guide says. | Yes | Fair comparisons | Trivial | None |
| Restart the averages after a lock edit or game change (GTOpen) | Theta already does this for locks and trust-the-read levels | Avoids stalls | None | None |
| Lock-and-best-respond validation harness (GTOW protocol) for leaf-net preflop solves | Yes | Matches the validation users already accept | Small | None |
| Dynamic sizing on top of the warm-start size search | Study feature | Player value | Medium | It changes the tree, so report it as a study tool |
| Postflop value net, GTOW-style | Long-term | Seconds-level flops | Very high | GTOW's own error floor is 0.1–0.3 % of the pot |

---

## Ranked experiments for Theta

Ranked by expected gain per unit of effort, with accuracy risk as a veto. Experiments 1–3 are about leaf nets, 4–9 about
speed and correctness, and 10–14 are smaller or later.

| # | Experiment | Why | Measure | Cost |
|---|---|---|---|---|
| 1 | **K = 3–6 stratified flops per leaf-net spot, at the same pod budget as K = 1** | Directly attacks the 0.24-pot target noise that flattens the learning curve | Multi-flop whole-range and single-class error on the fresh FGS and ICM sets vs today's 3.7 / 6.0 | Low |
| 2 | **New leaf-net validation:** signed whole-range bias per end-player as the gate, a root-level "leaf-induced loss" test (solve preflop with the net, then evaluate against exact or `tournament: true` leaves), and a few hundred teacher labels used only to calibrate bias | The theory says bias at the root is what matters; this tells whether going from 3.7 % to 2 % even changes preflop play | Preflop frequencies and seat EVs vs exact | Low–moderate |
| 3 | **Flop-aware leaf net averaged over the 44 flop classes** (DeepStack's auxiliary-net pattern), plus harvested `nash` ends including early rounds, mixed 70/30 with random spots; then Huber loss, a total-prize-loss head and range-shape features as ablations | The literature's proven way to remove noise from flop-averaged targets, plus training on the spots real solves query | Same sets as #1; satellites separately | Moderate |
| 4 | **Suit isomorphism on the GPU: done on Metal and wgpu (2026-12-20); port to CubeCL left** | Measured on Metal: paired flops 1.36–1.80×, trips 2.67–3.96×, GPU memory down 37–68 % (breadth-first kernel) | CubeCL: GPU median time and memory, agreement tests vs CPU | Small |
| 5 | **Compensated GPU showdown sums** (fast math is already off in the Metal kernels) | Fixes the measured GPU-vs-CPU drift to a different near-equilibrium | Exact best response and strategy L1 vs CPU f64; kernel time | Small–medium |
| 6 | **Safe turn re-solve in Play:** Resolve + blueprint prior, plus Reach (flop and river off-tree bets already use the gadget); then the "expensive" nested variant | Closes "turn re-solving is unsafe"; the 2026 paper shows safety at roughly unsafe-level strength | Exact best response on small turns; LBR / AIVAT | Small–medium |
| 7 | **Correctness audit:** zero-opponent-reach skip (GTOpen's bug). Rounding bits and the restart of averages after lock edits are already in order | A cheap bug another solver actually hit | Unit and differential tests | Hours |
| 8 | **Measure near-equivalent rivers:** ε and strategy differences across same-rank flush-irrelevant rivers on real solves | Decides whether an opt-in fast mode and data-generation merging (2–3.7×) are worth building | Per-line ε, river best-response error | Small |
| 9 | **3-way reporting:** max, sum and mean δᵢ; fix the CCE sentence; build the Li–Huang certificate into any 3-way depth-limited or re-solve path | Fair comparison with GTOW and a stated-error guarantee nobody else has | n/a | Small |
| 10 | **Warm-start diagnostics, then "strategy as positive regrets" sized to a cold solve at T₀** | Explains the null results; abandon if the possible saving at 2 % is under about 20 iterations | Exploitability every 1–2 iterations over 10+ spot pairs, targets 2 / 1 / 0.5 % | Small |
| 11 | **GPU micro-tuning from GTOpen's pass** (action-count kernels, launch sizes), plus a per-machine "store vs recompute" knob | 5–10 % proven elsewhere; Pio's V4 says the bandwidth trade-off matters | Bench lock, release, medians | Small each |
| 12 | **ART/GTO 8-spot public benchmark** | The first citable cross-solver number for the Solver Field page | Time to 0.05 % averaged | About a day |
| 13 | **3-player leaf net as a correction on exact class-triple equity**, one fixed solver configuration and seed for all labels | Multiway preflop pots are where GTOpen ignores postflop play | Root-level test; δᵢ | High |
| 14 | **Rising precision, 8 → 16 at a measured trigger** | At most about 10 %, no memory saving; run only if the bench slot is free | Wall time to the same target | Medium |

**Not recommended:** learned or meta-learned warm starts; chaining nets (a turn net to label flops); a 32-bit final
phase; coalition or team reductions; a default QRE target (it changes the answer; keep it as an optional, reported
mode).

## Conclusion

The research changes where effort pays off. Theta's CFR core is already at or beyond the public state of the art on
precision, storage and multiway kernels. The remaining kernel wins are engineering parity, mainly accurate
sums on the GPU and the CubeCL kernel catching up with Metal (suit isomorphism included), not new algorithms. Neither published papers nor vendors reveal a CFR trick
Theta lacks; Pio's V4 is the only undisclosed one.

The real gap is in the leaf nets, and the problem is mostly the targets, not the model or the label depth. A net cannot
predict which flop was drawn, so averaging that noise out of the targets beats deeper labels. Once that is done, the
right question is no longer "how low can the per-class error go" but "how much does leaf bias move preflop play". Only
Theta can answer it, because it can compute the exact flop values the leaf net replaces.

Two things remain unknown and should be measured before building anything big: the size of the near-equivalent-river
error on real solves, and whether any warm start can beat DCFR's built-in forgetting at Theta's targets.
