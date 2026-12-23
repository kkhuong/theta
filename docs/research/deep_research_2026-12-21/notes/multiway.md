# Multiway (3+ player) equilibrium approximation in poker and how its error is measured

Scope: how research systems and commercial solvers handle 3+ player poker (postflop and preflop), which solution
concepts and error measures they use, and what Theta could adopt. Theta baseline (read from
[docs/reference/multiway.md](../../../../docs/reference/multiway.md), 2026-12): exact-card vector DCFR on 3 players, chip EV / ICM / bounties, side
pots, per-player exact `best_response_gain` reported in chips and % of pot, inclusion-exclusion showdown kernels
(`sweep_u`, `semi`, `two_way`), 4-way via conditioning on the smallest range, 16-bit storage, spike guard.

Research done 2026-12-21. Year marked on each source. "Vendor" = the seller's own claim, not independently measured.

## Q1. What Pluribus and 2023–2026 multiplayer work say about CFR in 3+ player games

### Takeaway
No method has a Nash guarantee for 3+ player poker. The field's practical error measure is a per-player best-response
gain (unilateral deviation), sometimes summed (NashConv) or maxed. A 2026 result shows that measure can also certify
multiway re-solving. Theta's per-player exact gain is already the standard. One sentence in Theta's docs about what
CFR converges to is imprecise and should be fixed.

### Cited Findings
- **Pluribus (Brown & Sandholm, Science 2019).** The authors write that a Nash equilibrium exists in any finite game,
  but efficient algorithms for finding one are lacking, and that their techniques are not guaranteed to converge to a
  Nash equilibrium outside two-player zero-sum games. The blueprint comes from self-play with an improved variant of
  MCCFR. The main breakthrough was a depth-limited imperfect-information search of a limited-lookahead subgame,
  balanced across all hands. The game was six-player NLHE. — [Pluribus paper (NSF PAR copy)](https://par.nsf.gov/servlets/purl/10119653); [Meta AI blog, 2019](https://ai.meta.com/blog/pluribus-first-ai-to-beat-pros-in-6-player-poker/)
- **Pluribus's error measure.** Pluribus reported head-to-head win rates against professionals, not exploitability.
  No 6-player best-response computation was possible at that scale. — [Pluribus paper](https://par.nsf.gov/servlets/purl/10119653) (results section: performance in mbb/game versus humans, variance-reduced with AIVAT).
- **Abou Risk & Szafron (AAMAS 2010).** They argued CFR agents may play well in multiplayer games despite no
  theoretical guarantee. Their 3-player limit hold'em CFR agents placed 1st and 2nd at the 2009 ACPC 3-player event.
  Earlier exact methods found ε-Nash only for 3-player jam/fold NLHE. — [Abou Risk & Szafron 2010](https://www.cs.ualberta.ca/~games/poker/publications/AAMAS10.pdf)
- **Szafron, Gibson et al. (AAMAS 2013), 3-player Kuhn.** CFR's Nash convergence guarantee does not hold for
  general-sum or multiplayer games. Empirically, CFR still found approximate Nash equilibria for 3-player Kuhn poker. —
  [AAMAS13 3-player Kuhn](https://www.cs.ualberta.ca/~games/poker/publications/AAMAS13-3pkuhn.pdf)
- **Gibson (PhD 2014) and Gibson & Szafron (IJCAI 2011).** Multiplayer CFR does provably avoid one thing: it puts no
  weight, asymptotically, on iteratively strictly dominated actions. This is the only structural guarantee in 3+
  player games. — [Gibson PhD thesis](https://www.cs.ualberta.ca/~games/poker/publications/gibson.phd.pdf); the
  statement is summarised in [arXiv 1804.04789](https://arxiv.org/html/1804.04789) ("Successful Nash Equilibrium
  Agent for a 3-Player Imperfect-Information Game", 2018).
- **Celli, Marchesi, Bianchi, Gatti (NeurIPS 2019).** Standard CFR with behavioral strategies can fail to reach a
  coarse correlated equilibrium in multiplayer general-sum sequential games. Their variants CFR-S (sampling joint
  pure plans each iteration) and CFR-Jr do converge to a CCE. Experiments: 3-player Kuhn and Leduc. — [arXiv 1910.06228](https://arxiv.org/pdf/1910.06228)
- **Peng & Rubinstein (2024), lower bound.** Under a complexity assumption, no polynomial-time learning dynamics
  converge to an ε-CCE of a three-player extensive-form game within fewer than about 2^(log^(1−o(1))|I|) iterations.
  Even the weak solution concept is hard in the worst case. — [arXiv 2406.02357](https://arxiv.org/pdf/2406.02357v1)
- **Ganzfried (June 2026), Projected Exploitability Descent.** Runs projected subgradient descent on a proxy of
  "multiplayer generalized exploitability" over sequence-form polytopes. Tested on generalized 3-player Kuhn. PED
  improves nearly monotonically. FP and CFR are much better early, so the best variant is the FP-PED hybrid (FP
  burn-in, then PED). A search-engine snippet reports 5-card 3-player Kuhn exploitability of 0.0016 with the proxy
  objective versus 0.0236 when optimising exploitability directly; I did not verify this in the full text. — [arXiv 2606.29169](https://arxiv.org/abs/2606.29169v1)
- **Quadratic-programming exact Nash for 3-player Kuhn (2025, v3).** After removing dominated actions, it computes
  exact Nash with a deviation gain of about 1.4e-17 in under 3 s, against Gambit's 40+ s. This only works for toy
  games. — [arXiv 2509.25618](https://arxiv.org/html/2509.25618v3)
- **Li & Huang (Nov 2026), Safe Subgame Resolving in Multiplayer Games.** This is the most relevant 2026 paper for
  Theta. It proves a conditional safety theorem for uncorrelated multiplayer subgame resolving: the resolved
  profile's best-response gap exceeds the blueprint's by at most four terms:
  - A_i^S: subgame value the blueprint promised but did not realise;
  - ε_i: the resolver's solve error;
  - Σ_q M_q: opponents' best-response gains inside the subgame above their promised values;
  - Θ: a "tax" on how much total utility can change. Θ is zero in constant-sum games, which includes every
    rake-free poker variant.

  The certificate needs one best-response pass per opponent inside the subgame. On 3-player Leduc and Kuhn with up
  to 6 players, uncertified resolving raised the gap above tolerance in 12–100% of updates. The certificate flagged
  every harmful update and accepted 41% (Kuhn) / 86% (Leduc) of updates. Code: github.com/lbn187/MultiPlayerSolver. —
  [arXiv 2611.25981](https://arxiv.org/abs/2611.25981v1)
- **GTOpen (open-source solver, Theta's vendored clone, Dec 2026).** Its docs say the same thing in product form:
  "There is no guarantee of reaching a Nash equilibrium, and a multiway equilibrium is not unique. The best-response
  gap still measures how much each seat could gain by deviating." They also note that ICM makes even heads-up
  general-sum. — `GTOpen/README.md` line 163 and `docs/technical_reference.md` line 307 (commit 24a4c3758).

### Inferences
- **Theta's doc sentence on convergence is imprecise.** `multiway.md` says "Average strategies of CFR in a 3-player
  game converge to a coarse correlated equilibrium." The no-regret result is that the empirical distribution of
  joint play (the product of each iteration's strategies, averaged over iterations) approaches the CCE set. Per-player
  average behavioral strategies, played independently, need not form a CCE (Celli et al. 2019). Suggested wording:
  "the time-averaged joint play approaches a (normal-form) coarse correlated equilibrium; the per-player average
  strategies that theta reports carry no equilibrium guarantee, so theta measures each player's exact
  best-response gain."
- **Error-measure vocabulary to adopt in reports:**
  - per-player gain δ_i = BR_i − EV_i (Theta has this);
  - max gain = max_i δ_i (ε in ε-Nash; Theta's `convergence[]` already reports it);
  - NashConv = Σ_i δ_i (OpenSpiel's standard name for this sum; definition from training knowledge, not from a
    source fetched here).

  Reporting both max and sum makes Theta's numbers comparable to papers and to GTO Wizard.
- **Multiway with stated error.** δ_i (exact, all three players, % of pot) is the strongest statement possible, since
  no global guarantee exists. Add a caveat line: "ε-Nash for unilateral deviation; says nothing about collusion or
  about which equilibrium."
- **Li & Huang's certificate fits Theta's 3-player leaf net and any multiway re-solving.** After re-solving a subtree
  with leaf values, run one BR pass per opponent in the subtree and accept the update only if the certificate bound
  holds. Cost is about one exploitability check per re-solve; Theta already has exact BR machinery. With rake the Θ
  term is nonzero but computable. Expected gain: a stated-error guarantee for depth-limited 3-way solving that
  neither GTO Wizard nor GTOpen claims publicly. Accuracy risk: low, since it is a check rather than a change to the
  solver.
- **Equilibrium non-uniqueness.** Two solvers, or two Theta runs with different schedules, can reach different
  low-gain strategies. Cross-solver comparisons of 3-way strategies (e.g. against GTOW) should compare δ_i, not
  action frequencies alone.

### Gaps
- I did not fetch the full Pluribus PDF to confirm the exact wording on Linear MCCFR or the 4-continuation-strategy
  leaf model. These are well known, but this session did not verify them.
- I did not read Ganzfried 2026's figures (exact exploitability numbers) or Li & Huang's NashConv/max-gap plots
  beyond the abstract.
- I found no 2023–2026 paper measuring CFR/DCFR convergence on real 3-way NLHE subgames (as opposed to Kuhn/Leduc).
  The public 3-way NLHE numbers come from GTO Wizard's blog (Q2) and Theta's own results.

## Q2. How commercial solvers handle multiway postflop

### Takeaway
GTO Wizard is the only vendor with published 3-way accuracy numbers. Its method is neural street-by-street solving
toward a QRE close to Nash. It reports river Nash distance < 0.1% of the pot and turn EV loss averaging ~0.2–0.24% of
the pot, measured by locking each player and best-responding the other two in a traditional solver. PioSOLVER's
3-way support could not be confirmed. MonkerSolver relies on hand abstraction, with no public accuracy numbers.

### Cited Findings
- **GTO Wizard AI 3-way benchmarks (blog, Aug 5 2025, vendor).**
  - Method: neural networks estimate future values so the solver works one street at a time. The river is solved
    exactly with no sampling or neural approximation. The target is "a QRE very close to Nash". Supports asymmetric
    stacks, side pots, rake and bunching.
  - River: 100 self-play-generated 3-way river spots, SPR 1–20. The average falls below 0.1% of the pot in about
    2 s, the worst case in about 4 s.
  - Turn error measure: each player's turn strategy is locked into a traditional solver, the other two best-respond
    through turn and river, and the locked player's EV loss is recorded; the figure is the mean over the three
    players.
  - Turn spots: 7 preflop configurations (8-max MTT chip-EV 25bb and 6-max NL500 100bb) × 25 random turns = 175
    spots, all SRPs with a checked-down flop, 3 bet sizes and 2 raise sizes.
  - Turn results: mean 0.2009% of the pot, median 0.1929%, worst 0.4401%. The text and chart disagree: "90% below
    0.31%" versus "94.3% below 0.33%".
  - Flop: no accuracy shown; the blog says it is "confident" of similar accuracy.
  - Tree sizes, HU versus 3-way: 959,502 vs 7,460,264 nodes (97.5bb, 75% bet, 100% raise); 1.5M vs 16.2M (18bb,
    two sizes). Adding a third player is "usually ≥8×".
  - Cost per iteration at equal node count: 3-way is about 1.5× HU on flop and turn, 2× on the river.
  - Street-by-street solving cuts the flop problem from 7.5M nodes to 259 (claimed 30,000×).
  - Their traditional 64-core solver needs "multiple minutes" for a 3-way turn at 0.1% Nash distance, and "multiple
    days, up to terabytes" for flops.
  - Average solve times, HU vs 3-way: flop 1.9 vs 5.1 s, turn 1.9 vs 3.4 s, river 0.8 vs 2.5 s.

  — [GTO Wizard AI 3-Way Benchmarks](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/)
- **GTO Wizard launch post (Aug 12 2025, vendor).**
  - Turn: "average Nash Distance of 0.24% ± 0.08% pot against maximally exploitative opponents"; most spots
    0.15–0.3%, few above 0.5%. River "always below 0.10%".
  - Imposes undisclosed tree-complexity limits ("prompt to simplify").
  - At launch: no ICM, bounties or dynamic sizing; 3-way only. Built on QRE plus upgraded nets.
  - "A third player can increase computational complexity by 1,000× or more."
  - The two GTOW posts give different turn figures for apparently the same benchmark: 0.24% here, 0.2009% in the
    benchmark post.

  — [Now Live: 3-Way Solving, Nodelocking 2.0](https://blog.gtowizard.com/now_live_3_way_solving_nodelocking_2_0_and_50k_icm_ft_sims/); press echo [PokerNews, Aug 13 2025](https://www.pokernews.com/news/2025/08/gto-wizard-becomes-even-more-powerful-3-way-postflop-spots-49408.htm)
- **GTO Wizard QRE.** GTOW's stated target is a quantal response equilibrium (a smoothed, logit-style equilibrium)
  rather than exact Nash. They frame multiway Nash as "ill-defined" (multiple equilibria) and use QRE as an
  equilibrium-selection device. — [Introducing QRE (GTOW blog)](https://blog.gtowizard.com/introducing-quantal-response-equilibrium-the-next-evolution-of-gto/) (not fetched in full; summarised from the 3-way benchmark post's reference to it)
- **GTO Wizard 3-way ICM postflop (Aug 2026, press, no accuracy stated).** 3-way postflop with ICM plus regular KO,
  PKO and TKO bounties; fields up to 4,000 players; nodelocks and profiles by tier. No method or accuracy published.
  — [Pokerfuse, Aug 21 2026](https://pokerfuse.com/latest-news/2026/8/gtowizard-launches-multiway-icm-postflop-solving/)
- **GTO Wizard multiway postflop limits (2026, press).** Postflop is capped at 3 players, with 9 "planned". The
  multiway AI supports stacks up to 250bb. — [PokerNews Feb 2026](https://www.pokernews.com/news/2026/02/gto-wizard-launches-multiway-preflop-solver-50550.htm); [PokerNews strategy article](https://www.pokernews.com/strategy/struggling-in-multiway-pots-gto-wizard-shows-the-answer-51069.htm)
- **PioSOLVER.** I found no official documentation of 3-way postflop solving. Third-party reviews conflict: one says
  Pio "supports multiway situations", another implies it was not designed for them. — [DeucesCracked solver comparison](https://www.deucescracked.com/tools/gto-solvers); [Pokerfuse solver overview](https://pokerfuse.com/learn-poker/tools/poker-solvers/) (both secondary, unverified)
- **MonkerSolver.** A third-party review says its abstraction engine buckets similar hands before solving, which is
  how it handles multiway pots and PLO/5-card PLO with any number of players. It gives "15–20 buckets" as typical for
  PLO postflop. No vendor accuracy metric found. — [VIP-Grinders MonkerSolver review](https://www.vip-grinders.com/poker-tools/monkersolver-review/) (secondary)
- **GTOpen (open source, Dec 2026).**
  - 3-way postflop is in beta: flop, turn and river, side pots, ICM. Its per-seat `exploit {path, exploiter}`
    endpoint is a per-player best response.
  - 3-way ICM uses an order-mass kernel (`eval::order_masses`, inclusion-exclusion over the four cards of the hands
    involved, strength-sorted running sums), mirrored on the GPU as `mw_icm_order` in `multiway/kernels.cu`. Its
    docs say this kernel "does more work per hand than the showdown itself".

  — `GTOpen/docs/technical_reference.md` lines 311–317, 439–442.

### Inferences
- **Theta's measure is stricter than GTO Wizard's turn measure.** GTOW averages three players' losses. Theta reports
  each player's exact gain and its max. When comparing, convert Theta's numbers to a "mean of δ_i" too, otherwise
  Theta looks worse on the same quality.
- **Theta is already at GTOW's 3-way accuracy band on its own benchmarks,** with a full-tree solve rather than nets:
  0.26–0.29% of the pot on the 3-way river at 250 iterations; monotone flop 0.195% after 100 iterations. The
  difference is time: GTOW's seconds versus Theta's minutes per flop. That speed gap is what the 3-way leaf net and
  GPU kernels are for.
- **A "stated error" report template that beats the market:** per-player δ_i in chips and % of the pot, their max
  and mean, the iteration count, plus the leaf-net certificate term when depth-limited. GTOW publishes only aggregate
  benchmark statistics, never per-solve error.
- **QRE as an option, not the default.** A logit-smoothed target picks a unique, smoother strategy in near-indifferent
  multiway spots; Theta's 1.2% plateau on the tiny 3-class test spot is the kind of case it helps. It would also
  stabilise the leaf-net teacher labels for the 3-player net, because smoother targets are easier to learn. Cost: a
  QRE solver variant (e.g. entropy-regularised CFR or magnetic mirror descent), moderate. Accuracy risk: QRE ≠ Nash;
  a δ_i floor proportional to the temperature has to be reported.

### Gaps
- PioSOLVER's multiway capability and accuracy are unverified: the official site was not fetched and search returned
  nothing official.
- MonkerSolver: no primary documentation on its bucketing, multiway algorithm (believed to be MCCFR) or accuracy.
- GTOW has published no flop 3-way accuracy, no ICM 3-way accuracy, and no preflop multiway accuracy.
- The exact definition behind GTOW's "Nash distance" for rivers (per-player mean, sum or max) is not stated in the
  2025 posts. The older "Understanding Nash Distance" page (old.gtowizard.com) did not resolve.

## Q3. Techniques to make 3-way solving cheaper

### Takeaway
The big wins are street-by-street depth-limited solving with learned leaf values (GTOW's ~30,000× claim) and
O(1)-per-hand inclusion-exclusion showdown kernels. Theta already has the kernels. Next come certified re-solving,
suit isomorphism, 16-bit storage and per-player pruning.

### Cited Findings
- **Street-by-street with neural leaf values (GTOW 2025, vendor).** 7.5M → 259 nodes on a flop; per-iteration cost of
  3-way about 1.5–2× HU at equal node count; tree ≥8× HU. — [GTOW 3-way benchmarks](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/)
- **Depth-limited search in multiplayer (Pluribus 2019).** Pluribus solves limited-lookahead subgames in real time,
  in place of the full blueprint, for 6 players. — [Pluribus](https://par.nsf.gov/servlets/purl/10119653)
- **Safety of multiway re-solving (Li & Huang 2026).** See Q1. The certificate makes depth-limited multiway solving
  checkable at the cost of one BR pass per opponent. — [arXiv 2611.25981](https://arxiv.org/abs/2611.25981v1)
- **Card removal in 3-way showdowns, GTOpen.** Exact order masses for opponent pairs by inclusion-exclusion over the
  4 cards of the two hands, with strength-sorted running sums. GTOpen ships CPU and GPU (CUDA) versions; 3-way ICM
  is slower than chip EV. — `GTOpen/docs/technical_reference.md` line 315
- **Card removal in 3-way showdowns, Theta.** Already has O(1)-plus-touching-hands kernels for chip EV (`sweep_u`)
  and ICM (`semi`, `PairSweep`), plus `two_way`, which drops a folded player to card removal only. Measured speedups
  versus the earlier dense kernels: 5.4× (semi), 4.6× (folded traverser). — [docs/reference/multiway.md](../../../../docs/reference/multiway.md)
  (internal, 2026-12-16)
- **Precision in 3-way terminals (Theta, internal).** Inclusion-exclusion sums cancel. Theta computes them in f64
  and zeroes values below 1e-12 of the terminal's scale, so that fully blocked hands get an exact 0 and regret
  matching sees exact ties; without this, tiny spots drifted apart. — [docs/reference/multiway.md](../../../../docs/reference/multiway.md)
- **Dominated-action removal.** The QP exact-Nash paper removes dominated actions before solving 3-player Kuhn. CFR
  itself asymptotically zeroes iteratively strictly dominated actions (Gibson). — [arXiv 2509.25618](https://arxiv.org/html/2509.25618v3); [Gibson PhD](https://www.cs.ualberta.ca/~games/poker/publications/gibson.phd.pdf)
- **Pruning interaction with learned leaves (GTOpen, 2026).** Regret-based pruning was turned off under learned leaf
  values. A pruned line keeps stale average strategies, its leaf corrections are priced from stale ranges, and a best
  response then finds a gain the solve never sees. — `GTOpen/docs/technical_reference.md` line 224
- **Team/coalition reductions.** Celli et al.'s CFR-Jr (2019) and the team-game literature target correlated
  equilibria and team-maxmin. They do not reduce cost for independent-player poker (Nash). — [arXiv 1910.06228](https://arxiv.org/pdf/1910.06228)

### Inferences
- **Highest-value item: a 3-player leaf net plus certified re-solve.** It turns minute-scale flop solves into
  street-sized ones. Expected gain: one to three orders of magnitude on flop and turn spots (GTOW's numbers suggest
  this). Cost: high (data, training, three-range inputs). Accuracy risk: medium, and controlled by the exact river
  solve plus the Li–Huang certificate and the exact δ_i check over the full tree on benchmark spots.
- **GPU 3-way kernels.** GTOpen's CUDA `mw_icm_order` is evidence that the order-mass kernel maps to the GPU. Theta's
  `PairSweep` is the same algorithmic family, so a Metal/CubeCL port is plausible. Keep f64 or compensated (Kahan)
  sums: GPU f32 inclusion-exclusion will hit the cancellation noise Theta already guards against. Alternatively,
  compute per-card masses in f32 and do the final subtraction in f64 or with a scale guard; test against the
  reference kernels.
- **Pruning.** Regret-based pruning per player in 3-way is plausible: a third player's folded or near-zero-reach
  lines are a large share of 3-way nodes. If Theta adds pruning together with leaf nets, follow GTOpen's lesson:
  re-price pruned lines before measuring δ_i, or disable pruning under learned leaves.
- **Do not pursue team or coalition reductions.** They solve a different concept.

### Gaps
- I found no published 3-way regret-based-pruning measurements.
- I found no source on mixed-precision (f16/f32) 3-way terminal error in any vendor's solver.

## Q4. How multiway value is approximated for preflop

### Takeaway
Products either solve preflop with learned postflop values (GTOW 2026, no accuracy published) or price multiway
leaves as plain showdown equity (GTOpen), which ignores postflop play. Monker-style tools bucket and solve through
the river. Nobody publishes multiway preflop leaf error.

### Cited Findings
- **GTO Wizard multiway preflop solver (Feb 4 2026, press).**
  - Up to 9 players; "trained over billions of hands" across stack, blind, rake and ante combinations.
  - Fast Mode: shorter lookahead, more frequent re-solves. Classic Mode: street by street, suited to nodelocks.
  - No quantified accuracy. ICM preflop was "upcoming" at the time.

  — [PokerNews Feb 2026](https://www.pokernews.com/news/2026/02/gto-wizard-launches-multiway-preflop-solver-50550.htm); [PokerListings](https://www.pokerlistings.com/news/gto-wizard-rolls-out-custom-multiway-preflop-solving)
- **GTOpen preflop (Dec 2026).**
  - Works on 169 classes. Heads-up flop leaves use a learned correction (`leafnet`). "Multiway leaves are priced as
    showdown equity with no postflop play, so multiway ranges are the least reliable."
  - The default 3+ live-player leaf is `coupled_deck_v1`: 1,024 fixed latent-strength samples. It replaced a product
    of heads-up equities, which "could substantially undervalue multiway calls".
  - Optional `three_way_table_v1`: exact class-triple equities over 20,000 boards per triple, joint card removal at
    class level. It costs about 4.8M multiply-adds per 3-way terminal and seat.
  - Its docs say pot conservation and a small BR gap "do not establish accurate real-game equity or a unique
    multiway Nash strategy".
  - For ICM, the HU leafnet value with a k = 0.4 factor gave a range-average error of 1.5% of the pot (RMS) against
    exact flop solves, versus 2.7% for the balanced model (24 pots, 4 ICM games).

  — `GTOpen/README.md` line 160; `docs/technical_reference.md` lines 214–224, 303
- **ICM in multiway.** GTOpen and Theta both value terminals by Malmuth–Harville ICM. GTOpen notes that ICM makes even
  HU general-sum, so the BR gap is the only error measure. — `GTOpen/docs/technical_reference.md` lines 307, 313
- **"Kind means" (k-means bucketing for leaves) in research.** I found no primary source in this session. MonkerSolver
  is reported to bucket hands. — [VIP-Grinders review](https://www.vip-grinders.com/poker-tools/monkersolver-review/) (secondary)

### Inferences
- **A 3-player postflop leaf net is ahead of GTOpen and likely comparable to GTOW** for preflop multiway pots.
  GTOpen's shipped baseline ignores postflop play in multiway pots entirely. Theta's 3-way postflop engine can
  generate exact teacher labels: per-class, per-player values at flop roots for three ranges.
- **The minimum viable improvement over equity leaves** is a learned correction on top of exact 3-way equity, the
  same shape as GTOpen's HU `leafnet` "balanced + correction". The 3-way exact class-triple equity table is a cheap
  base; the net learns the realization correction. Report the leaf error as GTOpen does (RMS of the range-average
  value against exact solves, % of the pot) and the preflop δ_i measured against the net's own outputs at the final
  ranges. GTOpen found that measuring against lagged leaf values understated the gap about 3×.
- **ICM multiway leaves.** GTOpen's single k-factor reached 1.5% RMS for HU. For 3-way ICM, train on Theta's exact
  3-way ICM solves directly rather than scaling chip values.

### Gaps
- No public accuracy figure for any commercial multiway preflop solution (GTOW, Monker, HRC postflop).
- I did not find research on multiway leaf-value networks (3+ ranges as input) beyond GTOW's undisclosed system. I
  found no source for "kind means" in this context; it may be an internal Theta term.
