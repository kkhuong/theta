# Safe subgame re-solving for turn/river inside a flop solution (Theta)

Scope: re-solving turn/river subgames inside a flop solution (finer sizes, node locks, Play vs Theta real-time re-solves), and nested solving with leaf nets. Theta's state, from its own docs (read-only, 2026-12-21): after a depth-limited flop solve, Play re-solves turns and rivers exactly. Off-tree bets on the flop and river go through the resolve gadget (safe); on the turn the street is re-solved with the size added (unsafe) ([docs/reference/play.md](../../../../docs/reference/play.md)). ROADMAP lists "Safe re-solving on the turn in Play vs Theta Solver" as open and N5 "instant local re-solves for study edits, then a warm full re-solve". [docs/research/methods_2026-12-15.md](../../../../docs/research/methods_2026-12-15.md) records: Play's river gadgets took exploitability from 2.4–7.3 % to 0.04–0.11 % of the pot, "turn re-solving is unsafe" today, and the 2026 refinement paper was tried only "partly" ("resolve, max-margin and a trembling stand-in"), with subgames too small to separate the gadgets. ROADMAP also says a turn solved to 0.3 % with one size added, warm-started via `warm::transfer`, starts at 3.3 % of the pot and needs 200 of a cold solve's 240 iterations (results/warm_start_2026-12-18).

## Q1. Methods, guarantees, required constraints, cost

### Takeaway
Every re-solving method that comes with a guarantee needs the opponent's counterfactual values (CFVs) at the subgame root plus the re-solver's own range. Resolve and Maxmargin (gadget games) guarantee "no worse than the blueprint". Reach variants improve on that by crediting the opponent's earlier mistakes ("gifts"). Unsafe re-solving (fixed ranges from the blueprint) has no guarantee but usually measures best. The best recent work (2026) keeps the safe gadget and picks a refined equilibrium in it, with a blueprint prior. This gets most of the gain unsafe re-solving gets while staying provably safe. For 3+ players the only result is a 2026 post-hoc certificate, not a construction.

### Cited Findings
- **Unsafe re-solving (Brown & Sandholm 2017):** assumes both players played the blueprint before the subgame, and builds one chance node that deals subgame roots in proportion to their blueprint probability. No safety guarantee. — [Brown & Sandholm 2017, NeurIPS best paper](https://ar5iv.labs.arxiv.org/html/1705.02955)
- **Resolve, i.e. the CFR-D gadget (Burch, Johanson & Bowling 2014, defined in Brown & Sandholm 2017):** before each subgame root the opponent chooses to enter, or to take an alternative payoff equal to its blueprint counterfactual best-response value (CBV). The result is safe: never more exploitable than the blueprint. — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- **Maxmargin (Moravčík et al. 2016):** same augmented subgame, but maximizes the minimum margin (blueprint CBV minus new CBV) over the opponent's top infosets. Iterative solvers run it through a gadget game. Safe. — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- **Reach-Maxmargin / Reach-Resolve (2017):** add to each alternative payoff lower bounds on "gifts", the value the opponent gave up through earlier suboptimal actions. Theorem 1: exploitability is ≤ the blueprint's, minus a reach-weighted margin term (assumes nonnegative reach margins and disjoint subgames). Gifts must be split among subgames; the experiments split them equally. — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- **Estimate / Distributional (2017):** set the alternative payoff to an estimate of the equilibrium CBV (computed in the abstraction). Theorem 2: exploitability ≤ exp(σ*) + 2Δ, where Δ is the estimate error. Not safe in general. "Distributional" treats alternative payoffs as normal random variables and uses a softmax (Hedge) gadget. — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- **Nested re-solving / Libratus (2017):** "applied nested subgame solving (solved with CFR+) upon reaching the third betting round, and in response to every subsequent opponent bet thereafter". The blueprint came from MCCFR with negative-regret pruning, and Libratus used no information abstraction during play. It beat 4 top professionals over 120,000 hands by 147 mbb/hand. — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- **DeepStack continual re-solving (Moravčík et al. 2017):** carries only its own range and an opponent CFV vector, one value per opponent hand. The CFVs are upper bounds on what each opponent hand can get. Updates by event:
  - own action: take the opponent CFVs from the re-solve for that action, and Bayes-update own range;
  - chance card: take the CFVs computed for that card, and zero out blocked hands;
  - opponent action: no update at all.
  - Gadget: CFR-D. Max-margin was tried, but "the CFR-D gadget performed better in early testing."
  - Bounds: exploitability < k₁ε + k₂/√T for one step (ε = value-net error), and (d+1)k/√T + (2d+1)jε over d re-solves. Sparse action sets void the guarantee.
  - Iterations: 1,000 per round, 2,000 on the river. Median 2.3 s per action on one GTX 1080. LBR found no positive exploit.
  - — [DeepStack, Moravčík et al. 2017](https://ar5iv.labs.arxiv.org/html/1701.01724)
- **Depth-limited solving with several opponent continuations (Brown, Sandholm & Amos 2018, Modicum):** at the depth limit the opponent picks among k continuation strategies, so each leaf has several values. Safety uses a constraint that the opponent's root-infoset value cannot exceed the equilibrium value. Modicum ran unsafe nested solving on rounds 1–2 and the first round-3 subgame, then Reach re-solving with alternative payoffs from the previous subgame. It beat BabyTartanian8 by 6±5 mbb/g and Slumbot by 11±9 at about 20 s per hand on 4 CPU cores. Single-value leaves gave −1±15 vs Slumbot. — [Brown, Sandholm & Amos 2018](https://ar5iv.labs.arxiv.org/html/1805.08195)
- **ReBeL (Brown et al. 2020):** re-solves at public belief states with CFR-D and a value net conditioned on the beliefs. It uses no gadget or CFV constraints: "safe search can be achieved without any additional constraints", by passing beliefs from a randomly sampled CFR iteration at test time. Bound: δC₁ + δC₂/√T. Known weakness: the sampled iteration can be an early, poor one; the mitigation is Linear CFR. HUNL: +45±5 vs Slumbot; LBR 881±94 mbb/g. — [ReBeL 2020](https://ar5iv.labs.arxiv.org/html/2007.13544)
- **Student of Games (Schmid et al., Science Advances 2023):** continual re-solving with the Burch 2014 gadget (opponent terminates with the summarized CFVs or follows). The opponent range is regularized as 0.5·r + 0.5·r_prev. Off-tree states are re-solved from the closest earlier state with one added branch. Bound: (5D+2)(Fε + NU√(A/T)), linear in game length. HUNL: +7±3 vs Slumbot; LBR (fold/call) 434±9, with no exploit found. — [Student of Games](https://ar5iv.labs.arxiv.org/html/2112.03178)
- **Knowledge-limited subgame solving (Zhang & Sandholm 2021):** 1-KLSS prunes nodes no longer reachable. It is not safe in theory. Safety returns if results are folded back into the blueprint or if the infosets where it runs are limited. Empirically it always reduced exploitability in medium games. — [Zhang & Sandholm 2021](https://arxiv.org/pdf/2106.06068); safety fixes also in Liu et al. ICML-23 per [Sandholm lecture slides 2026](https://www.cs.cmu.edu/~sandholm/cs15-888F26/Lecture_19-20_Safe_RL_Subgame_Solving_and_Knowledge-Limited_Subgame_Solving.pdf) (slides not fetched in full; cited via search snippet)
- **Full gadget (Milec, Kubíček & Lisý, arXiv 2112.12594, versions through ~2024):** continual depth-limited responses against opponent models. Soundness needs a "full gadget", whose size grows linearly with the number of re-solving steps, so total cost is quadratic in depth. — [Milec et al.](https://arxiv.org/pdf/2112.12594) (via search snippet)
- **Gadget-game refinements (Kubíček, Lisý & Sandholm, arXiv 2601.17131, Jan 2026, IJCAI 2026):**
  - Different Nash equilibria of the same gadget game differ widely in full-game exploitability.
  - They propose gadget-game sequential equilibria (GGSE): trembles ε·π^P only at the auxiliary (opponent enter/terminate) infosets, with prior π^P.
  - Some GGSE always does at least as well as any Nash equilibrium of the gadget.
  - Refined equilibria cut exploitability by >50 % vs vanilla CFR / sequence-form solutions.
  - Resolve with a blueprint prior is "comparable to unsafe" while staying safe. With a prior, Resolve beat Maxmargin in Leduc. Maxmargin is not strictly better than Resolve.
  - CFR needs only a basis-matrix change on the auxiliary infosets: little extra cost per iteration, possibly more iterations.
  - Games: Goofspiel 5/7, Leduc, Liar's Dice. No HUNL.
  - — [Kubíček et al. 2026](https://arxiv.org/html/2601.17131v1)
- **Multiplayer (Li & Huang, arXiv 2611.25981, 19 Nov 2026):**
  - First conditional safety theorem for uncorrelated multiplayer re-solving, as a post-hoc certificate.
  - The increase in each player's best-response gap is bounded by 4 terms: the promised subgame value, solver error, opponents' in-subgame best-response gains, and a structural term that is 0 in constant-sum games ("including all rake-free poker variants").
  - Cost: one best-response pass per opponent inside the subgame.
  - Unguarded re-solving pushed the gap past tolerance in 12–100 % of updates (3-player Leduc; Kuhn with up to 6 players). The certificate flagged all of them and accepted 41 % (Kuhn) and 86 % (Leduc) of updates. Falling back to the blueprint on rejection gave zero harmful updates.
  - — [Li & Huang 2026](https://arxiv.org/abs/2611.25981)

### Inferences
- For Play's turn re-solve, Theta already holds everything Resolve or Maxmargin needs: the depth-limited flop solve gives the opponent's per-hand CFVs at each turn root, and Theta tracks its own range. The DeepStack update rules mean no extra bookkeeping for opponent actions.
- Cheapest strong option, in order:
  1. Resolve gadget plus a blueprint prior / GGSE tremble at the auxiliary infosets (2026). This changes only the enter/terminate node inside existing DCFR.
  2. Reach (gifts) on top, since flop mistakes by the human in Play are common, so gifts are large.
- The Li & Huang certificate is the only practical safety check for Theta's 3-way re-solves. Rake-free means the structural term is 0, but ICM payouts are not constant-sum in chips → the structural term is nonzero in ICM spots (inference).

### Gaps
- No HUNL-scale measurement of GGSE/prior gadgets exists. Their games are Leduc-scale.
- I did not read the Liu et al. ICML-23 KLSS safety fix or Zhang & Sandholm 2025 (dark chess).
- The Milec full-gadget date (2021 preprint, later versions) is not verified.

## Q2. How practical poker tools re-solve subtrees; do they claim safety?

### Takeaway
No commercial tool I could verify documents a safe-re-solving construction. PioSOLVER exposes subtree solving (`solve_partial`, `solve_all_splits`, the old `rebuild_forgotten_streets`, now `rebuild_tree`) with no statement of what is held fixed and no safety claim. GTO Wizard AI computes in real time with nets and offers "dynamic sizing", but publishes no method.

### Cited Findings
- **PioSOLVER UPI** (current docs):
  - `solve_partial` "solve[s] a tree from given node to accuracy set by set_accuracy".
  - `solve_all_splits` solves "all parts of the tree from either turn or river", e.g. after rebuilding the forgotten streets of a small save.
  - `rebuild_forgotten_streets` was "Removed in 3.10. Use rebuild_tree instead."
  - `explo_partial` returns a subtree's exploitability.
  - `lock_node` / `set_strategy` lock per-combo strategies; `add_line` / `remove_line` edit the tree.
  - No entry claims exactness or safety, or says what is held fixed above the node.
  - — [PioSOLVER UPI commands](https://www.piosolver.com/docs/upi/commands)
- **GTO Wizard AI:**
  - "combines equilibrium-finding algorithms with deep learning" and "computes strategies in real-time".
  - "approximates Nash Equilibrium strategies … across arbitrary stack depths and bet sizes".
  - Beat Slumbot by 19.4±4.1 bb/100 over 150k hands (2022).
  - The paper gives no re-solving, safety or exploitability details.
  - — [GTO Wizard Benchmark, Provost et al., arXiv 2603.23660, Mar 2026](https://arxiv.org/html/2603.23660)
- **GTO Wizard "dynamic sizing":** the user picks a set of sizes per node and the AI chooses among them. This is a top-tier feature of AI custom solves. Source is a user forum post, not official. — [GTO Wizard feedback board](https://gto-wizard.nolt.io/486)
- **GTO Wizard's MIT Poker 2024 repo:** says value nets "predict the values of each hand in each player's range, assuming optimal play" so that depth-limited subgames solve fast. That bot used an equity heuristic instead. — [gtowizard-ai/mitpoker-2024](https://github.com/gtowizard-ai/mitpoker-2024)
- **Pio node locking:** lock a node, re-solve, get the maximally exploitative response. Commercial blog, not official. — [vip-grinders review](https://www.vip-grinders.com/?p=144391)

### Inferences
- Pio's turn/river rebuild almost certainly re-solves each turn/river split with reach probabilities fixed from the stored flop strategy, i.e. unsafe/fixed-range re-solving. This is my inference from the command semantics, not documented. Within a full Pio solve this is fine: the flop strategy is an approximate equilibrium of the same tree, so the error is only flop convergence error. It is not fine once sizes change below.
- Theta's selling point can be "safe and measured": show the gadget's exploitability bound (Pio has `explo_partial` but no safety).

### Gaps
- No official doc for Pio's internal rebuild semantics, GTO Wizard's re-solving/dynamic-sizing algorithm, or the claimed exploitability.
- postflop-solver (b-inary) was not checked in this session. From memory it has node locking but no subtree re-solving; unverified.

## Q3. Re-solving with different action abstractions (added sizes) and with node locks

### Takeaway
Adding sizes *inside* the re-solved subgame is safe with Resolve/Maxmargin: the guarantee is relative to the opponent's blueprint CBVs, so a finer subtree only adds options to the re-solver. An off-tree opponent bet must be handled by nested re-solving, which crushes action translation (1,465 → ~119–150 mbb/h). Node locks are not covered by safety theorems: a lock on the *opponent* turns the problem into exploitation, which needs safe-exploitation methods. A lock on the re-solver's own nodes keeps the gadget valid, but the safety bound becomes "no worse than the blueprint under the same lock".

### Cited Findings
- Brown & Sandholm 2017 adapt all their techniques to opponent actions outside the abstraction. Nested re-solving "significantly outperforms" action translation, with two variants:
  - inexpensive: a subgame after the off-tree action, with estimated alternative payoffs;
  - expensive: re-solve from the node before the action, including the new action.
  - Table 4 (3 bet sizes, mbb/h): randomized pseudo-harmonic mapping 1,465; Resolve 150.2; Reach-Maxmargin (Expensive) 149.2; Unsafe (Expensive) 148.3; Maxmargin 122.0; Reach-Maxmargin 119.1.
  - — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- DeepStack notes that its sparse action sets (fold, call, 2–3 bets, all-in) void its soundness theorem. Re-solving does not repair abstraction loss inside the re-solved tree. — [DeepStack 2017](https://ar5iv.labs.arxiv.org/html/1701.01724)
- Modicum, flop NLHE: single-value depth-limited leaves did worse than action translation for an off-tree bet. With 16 values per leaf it approached having the bet in the abstraction. — [Brown, Sandholm & Amos 2018](https://ar5iv.labs.arxiv.org/html/1805.08195)
- Safe exploitation, i.e. using opponent models / locks inside subgames without being exploitable beyond a margin: Liu et al. NeurIPS 2022 and Ge et al. ICML 2024 ("Safe and Robust Subgame Exploitation"), already in Theta's research notes. — [Ge et al. 2024](https://personal.ntu.edu.sg/boan/papers/ICML24_Subgame.pdf); full gadget for opponent models in [Milec et al.](https://arxiv.org/pdf/2112.12594)

### Inferences
- **Study "add a turn/river size" (N5):**
  - Resolve gadget at the street root, with alternatives = the parent solve's opponent CBVs. The local answer is then exploitability-no-worse than keeping the old subtree.
  - The upstream (flop) strategy is not re-optimized. The gadget answer is therefore "best given the flop is fixed", which differs from a full re-solve with the new size. Report both, as N5 plans.
  - Expect gadget re-solve cost ≈ turn-subtree solve plus small overhead; the gadget adds one binary node per opponent hand.
- **Node locks:**
  - Opponent locked inside the subgame: the gadget's opponent-CFV constraint still protects against the *unlocked* opponent. But the user's intent is exploitation, so plain fixed-range (unsafe) re-solving is the correct study answer for "what beats this lock".
  - Theta should label it as such, not as "safe".
  - Locks above the subgame change the arriving ranges and CFVs, so the parent solve must be recomputed or the gadget alternatives refreshed.
- **Play mode:** a human's off-tree flop or river bet already gets a nested safe re-solve, rooted after the bet; the turn does not yet. Because re-solving is cheap at Theta's speeds, prefer the "expensive" variant (re-solve from the node before the bet), which removes translation error entirely.

### Gaps
- No published number for gadget re-solving vs full re-solve when the *re-solver* gains new sizes in HUNL (only off-tree opponent actions are measured).
- No source on safety of re-solving under node locks per se.

## Q4. Measured exploitability effects in published experiments

### Takeaway
On HUNL-derived games (2017), unsafe re-solving cut blueprint exploitability 4–17× but blew up once (Large Flop, 30k buckets: 41 → 397 mbb/h). Safe Resolve/Maxmargin cut it only ~1.3–3×. Estimate + Reach + Distributional matched unsafe without the blow-up. 2026 refinements recover unsafe-like gains with safety in small games.

### Cited Findings
- Brown & Sandholm 2017, exploitability (mbb/h) by bucket count. Turn NLTH rows are for 200 / 2,000 / 20,000 buckets.

  | Method | Small Flop NLFH (200 / 2k / 30k) | Large Flop NLFH (200 / 2k / 30k) | Turn NLTH (200 / 2k / 20k) |
  |---|---|---|---|
  | Trunk | 88.69 / 37.37 / 9.128 | 283.7 / 165.2 / 41.41 | 684.6 / 465.1 / 345.5 |
  | Unsafe | 14.68 / 3.958 / 0.5514 | 65.59 / 38.22 / **396.8** | 130.4 / 85.95 / 79.34 |
  | Resolve | 60.16 / 17.79 / 5.407 | 179.6 / 101.7 / 23.11 | 454.9 / 321.5 / 251.8 |
  | Maxmargin | 30.05 / 13.99 / 4.343 | 134.7 / 77.89 / 19.50 | 427.6 / 299.6 / 234.4 |
  | Reach-Maxmargin (not split) | 24.87 / 9.807 / 2.588 | 130.3 / 66.79 / 16.41 | 333.4 / 229.4 / 175.5 |
  | Reach-Estimate + Distributional (not split) | 9.560 / 4.924 / 1.733 | 49.13 / 37.22 / 8.777 | 113.3 / 83.24 / 70.68 |

  — [Brown & Sandholm 2017](https://ar5iv.labs.arxiv.org/html/1705.02955)
- DeepStack, ReBeL and SoG report no full-game HUNL exploitability, only LBR and head-to-head results:
  - DeepStack: LBR found no exploit.
  - ReBeL: LBR 881±94 mbb/g; +45 vs Slumbot.
  - SoG: +7 vs Slumbot; LBR 434±9.
  - — [DeepStack](https://ar5iv.labs.arxiv.org/html/1701.01724), [ReBeL](https://ar5iv.labs.arxiv.org/html/2007.13544), [SoG](https://ar5iv.labs.arxiv.org/html/2112.03178)
- ReBeL in turn endgame hold'em ≈ 125 iterations of full-game tabular CFR; on Liar's Dice, exploitability 0.015–0.024 vs 0.001–0.002 for full-game CFR. — [ReBeL](https://ar5iv.labs.arxiv.org/html/2007.13544)
- Kubíček et al. 2026: refinements give >50 % lower exploitability than unrefined gadget solutions. Unsafe degrades as the blueprint improves, while Resolve + prior stays near unsafe's level. — [Kubíček et al. 2026](https://arxiv.org/html/2601.17131v1)
- Theta's own numbers (internal): river gadgets took 2.4–7.3 % → 0.04–0.11 % of the pot. — [docs/research/methods_2026-12-15.md](../../../../docs/research/methods_2026-12-15.md)

### Inferences
- The 2017 tables measure re-solving *with abstraction removed inside the subgame*; the trunk is abstract. Theta's case is different: an exact (unabstracted-card) flop solve with coarse sizes. There, unsafe re-solving's main risk is the flop being only approximately converged (and, in Play, the human deviating). It is not card-abstraction error. Expect gaps between methods smaller than in 2017. Theta's river result (gadget ≈ exact) is consistent with this.
- A sensible test matrix for the turn in Play, measured by E6 LBR/AIVAT plus exact best response on small turn spots:
  - Unsafe
  - Resolve
  - Maxmargin
  - Resolve + blueprint prior (GGSE)
  - Reach-Resolve
- Expected gain: modest when the flop is converged; large exactly when the human deviates on the flop (gifts) or bets off-tree.

### Gaps
- No public measurement exists of safe turn re-solving inside an *exactly solved* (no card abstraction) flop tree.
- No public measurement exists of how leaf-net error (depth-limited flop → turn) interacts with gadget choice at HUNL scale, beyond the DeepStack/SoG bounds (error terms linear in ε).
- No 2023–2026 poker-specific (HUNL) safe-re-solving benchmark was found. Recent work is on Leduc, Goofspiel, Liar's Dice and Kuhn.
