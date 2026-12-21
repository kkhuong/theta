# Lossless and near-lossless game reduction beyond suit isomorphism ("equivalent rivers")

Scope: is "solve one river and share it with every strategically identical river" already known, how it would be done,
what related reductions exist (with error bounds), what solvers do, and how often it could apply. Research date
2026-12-21. Several primary PDFs on cs.cmu.edu (GameShrink JACM 2007, Gilpin thesis 2009, Sandholm lecture 2025) timed
out on fetch; claims taken only from search snippets of those are marked as such.

## 1. Does Gilpin & Sandholm's GameShrink / ordered game isomorphism cover "equivalent rivers"? Later lossless work?

### Takeaway
Yes, in principle: GameShrink (2007) is exactly the general form of this idea. It merges sibling chance outcomes
(signals, public or private) whose subtrees are isomorphic under the game's signal ordering, and a Nash equilibrium of
the merged game is a Nash equilibrium of the original. But the condition is about the whole game (the relabelling must
hold everywhere, including the reach entering the river), and in hold'em it reduces to little more than suit
isomorphism. No later paper reports lossless merges of non-suit-isomorphic hold'em runouts; later "isomorphism" work
(2024–2025) is lossy hand abstraction. The narrower "same river subgame given these reaches" version appears
unpublished, and section 4 argues it almost never holds exactly.

### Cited Findings
- GameShrink (Gilpin & Sandholm, EC 2006 / JACM 2007) is "an algorithm for ordered game isomorphic abstraction
  transformation". It is a bottom-up dynamic program that merges all ordered-game-isomorphic nodes in Õ(n²), with n
  the number of nodes in the signal tree. Its main theorem is that a Nash equilibrium of the abstracted game,
  interpreted back, is a Nash equilibrium of the original. — [Sandholm CMU 15-888 lecture slides, 2025 (search snippet; PDF fetch timed out)](https://www.cs.cmu.edu/~sandholm/cs15-888F25/Lecture_10_practical_game_abstraction.pdf); [Fabien, Waterloo CS886 talk on the paper, 2008](https://cs.uwaterloo.ca/~klarson/teaching/F08-886/talks/Fabien.pdf)
- Rhode Island Hold'em (one private card, two public cards) has 3.1 billion game-tree nodes. Its unabstracted
  sequence-form LP has 91,224,226 rows and columns. After GameShrink the LP has 1,237,238, and GameShrink runs in
  about one second. — [Sandholm lecture slides (search snippet)](https://www.cs.cmu.edu/~sandholm/cs15-888F25/Lecture_10_practical_game_abstraction.pdf); [Gilpin GSI page](https://www.cs.cmu.edu/~gilpin/gsi.html)
- Lossy GameShrink relaxes the exact child matching: siblings count as isomorphic if their children match
  approximately. — [Sandholm lecture slides (search snippet)](https://www.cs.cmu.edu/~sandholm/cs15-888F26/Lecture_14_practical%20game%20abstraction.pdf)
- The ordered-signals framework covers card-drawing games without replacement. Fu et al. (2024) call its lossless
  isomorphism (LI) "extremely low compression". On HUNL/HULH their counts of LI classes vs potential-aware outcome
  isomorphism (POI, lossy) are: flop 1,286,792 vs 1,137,132; turn 55,190,538 vs 2,337,912; river 2,428,287,420 vs
  20,687. — [Fu, Xu, Bai, Zhao, Huang, arXiv 2403.11486 (2024, rev. 2025)](https://arxiv.org/html/2403.11486v3)
- Fu et al. (2025) define "signal observation ordered games" (SOOGs) and full-recall outcome isomorphism (FROI). They
  use LI (suit rotation) as ground truth, which "cannot be further compressed" without loss. FROI is not claimed to be
  lossless, and runout and board merging is not treated. Experiments are on Numeral211 Hold'em, with HULH used for
  class counts. — [Fu, Yin, Liu, Xu, Huang, arXiv 2510.15094 (2025)](https://arxiv.org/html/2510.15094v1)
- A 2026 survey-style paper calls isomorphic abstraction lossless but "limited" in compression, with the factor
  depending on game properties. — [arXiv 2605.10900 (2026), search snippet only](https://arxiv.org/pdf/2605.10900)

### Inferences
- GameShrink's definition (as summarised in the slides and later papers) merges two signals when their filtered
  subtrees are isomorphic and the leaf payoffs, which come from the ordering over signal combinations, match under the
  bijection. That is the "equivalent rivers" idea in full generality. The difference is that GameShrink works at the
  level of the game tree: the merge must hold for every strategy, so the combos relabelled into one another must be
  interchangeable everywhere, not just on the river. In hold'em, the only relabellings that do this for a whole turn
  or flop game are suit permutations, plus degenerate cases where every combo holding the ranks involved has zero
  reach.
- Theta already implements the hold'em-relevant core: postflop-solver-style suit isomorphism via `iso_mirrors` in
  `crates/theta-postflop/src/tree.rs`. That function merges a dealt card with its suit twin when the two suits
  hold the same board ranks and both ranges are symmetric under the swap. It shares node structure across rivers via
  `rivers.rs`: one river subtree *shape* per deal, with per-card rows and showdown tables. That is structural sharing,
  not strategy sharing.
- The Rhode Island ratio (≈74× on LP size) exceeds the 24× (4!) maximum of suit symmetry alone, which suggests
  GameShrink found more than suit symmetry in that tiny game. I could not verify from the primary PDF which merges
  produced the extra factor. Treat it as unconfirmed.

### Gaps
- The primary GameShrink JACM PDF and Gilpin's 2009 thesis timed out. I could not quote the exact definition of
  "ordered game isomorphic", or confirm whether the authors state that hold'em lossless merges reduce to suit
  isomorphism.
- I found no paper on lossless merging of public chance outcomes *within a subgame*, given fixed entering reaches,
  which is the "solve one river, copy to others" variant. This looks unpublished. The evidence of absence: searches for
  lossless/equivalent river or runout merges found only suit isomorphism (GameShrink LI, postflop-solver) and lossy
  hand abstraction (PAOI/FROI/EMD).

## 2. Near-lossless / bounded-loss abstraction: what bounds exist for merging chance outcomes?

### Takeaway
There is a mature bound theory for merging information sets and chance outcomes with payoff and chance-probability
error. It runs from Lanctot et al. 2012 (skew well-formed games, CFR only), to Kroer & Sandholm 2014/2016
(chance-relaxed skew well-formed games, algorithm-agnostic, reach-weighted), to Kroer & Sandholm 2018 (a unified
ex-post decomposition). These bounds would directly price a near-equivalent river merge. Recent poker abstraction work
(2024–2026) is about lossy hand clustering, not runout merging.

### Cited Findings
- Kroer & Sandholm, "Imperfect-Recall Abstractions with Bounds in Games" (arXiv 2014, EC 2016) give the first general,
  algorithm-agnostic solution-quality guarantees for Nash equilibria and approximate self-trembling equilibria computed
  in imperfect-recall abstractions and played in the original game. Their CRSWF ("chance-relaxed skew well-formed")
  games allow both reward (payoff) error and nature-probability error between merged information sets. — [arXiv 1409.3302](https://arxiv.org/abs/1409.3302)
- Form of their bound: a maximum over action sequences of a sum over heights. At each information set, reward error
  plus 2×transition (nature-probability) error, weighted by the probability of reaching that set, plus a distribution
  error term. A Nash equilibrium of the CRSWF abstraction is an ε-Nash equilibrium of the original, and bounded-regret
  strategies give ε-self-trembling equilibria. — [ar5iv 1409.3302](https://ar5iv.arxiv.org/html/1409.3302)
- Tightness: on die-roll poker the bound was within a few orders of magnitude of the regret CFR actually reached. On
  correlated die-roll poker it was "at the same order of magnitude". It is loose (above the maximum payoff) for very
  coarse abstractions. They call their bounds "exponentially stronger" than Lanctot et al. 2012's, which grew linearly
  with the number of information sets and applied only to CFR. — [ar5iv 1409.3302](https://ar5iv.arxiv.org/html/1409.3302)
- Kroer & Sandholm, "A Unified Framework for Extensive-Form Game Abstraction with Bounds" (NeurIPS 2018) give an exact,
  ex-post decomposition of abstraction error and the first bounds for ε-Nash equilibria computed in abstractions. They
  show by counterexample that some structural assumption is needed for ex-ante bounds. — [NeurIPS 2018 paper](https://papers.neurips.cc/paper_files/paper/2018/file/aa942ab2bfa6ebda4840e7360ce6e7ef-Paper.pdf); [Kroer PhD thesis, CMU 2018](https://www.csd.cmu.edu/sites/default/files/phd-thesis/ckroer_thesis.pdf)
- Potential-aware / outcome-based abstraction (EMD, PAOI) is lossy hand clustering for full-game abstraction. Fu et al.
  show that PAOI over-merges in late phases, from 2.4 billion LI river classes down to 20,687. — [arXiv 2403.11486](https://arxiv.org/html/2403.11486v3); [arXiv 2510.15094](https://arxiv.org/html/2510.15094v1)

### Inferences
- How a bound would apply to a merged river pair (r1, r2) in Theta: map each combo live on r2 to a combo live on r1
  (identity where possible, suit-relabelled otherwise). Then:
  - **Reward error** is the payoff mismatch of the unmatched combos (those blocked by r1 but not r2, and vice versa),
    plus any showdown-ordering differences.
  - **Chance error** is the difference in reach mass between matched combos.
  Both are cheap to compute exactly per turn line from the current reaches. That gives an ex-post ε that could gate the
  merge, as in the spike-guard philosophy of flagging instead of silently trusting.
- Applying the Kroer–Sandholm bound to Theta's numbers is my own extrapolation. Their experiments were on die-roll
  poker, not hold'em.
- A safer use of near-equivalence is a **warm start**, not a merge: solve r1, start r2 from r1's (relabelled)
  strategy, and keep r2's own regrets. This is exact at convergence and only changes speed. Theta already has
  warm-start infrastructure (`tests/warm_start.rs`). This is my suggestion, not a published method.

### Gaps
- I found no 2023–2026 paper on bounded-loss merging of *public* runouts in a subgame solver. The recent abstraction
  papers I found (2024, 2025, 2026) are about private-hand classes.
- I did not fetch Lanctot et al. 2012 (ICML) directly. Its description here comes from Kroer & Sandholm's summary.

## 3. What do open and commercial solvers do? Does any merge non-suit-isomorphic runouts losslessly?

### Takeaway
None that I could find. Every solver I could inspect or find documentation for uses suit isomorphism only, and some
disable it on the turn by default. GTOpen and robopoker (vendored locally) do nothing beyond suit isomorphism for
runouts. robopoker's lossy river abstraction is equity bands for full-game blueprint training, not subgame solving.

### Cited Findings
- postflop-solver (b-inary) combines isomorphic turn and river chance nodes into one: on a monotone flop the three
  non-dealt suits are isomorphic, so two of the three are skipped. Code: `card.rs::isomorphism` checks
  `range[p].is_suit_isomorphic(s1, s2)` for both players and equal board ranks per suit (read locally at
  `postflop-solver/src/card.rs` lines 247–290). — [postflop-solver GitHub](https://www.github.com/b-inary/postflop-solver)
- PioSOLVER's UPI protocol (documentation for version 1.6, 2015) has `set_isomorphism <flop on/off> <turn on/off>`,
  defaulting to on for the flop and *off* for the turn. — [PioSOLVER UPI documentation (search snippet)](https://cdn.shopify.com/s/files/1/0769/9693/files/UPI-documentation_a376d6ff-e8ef-4b92-992e-5ea129b0fe7d.pdf)
- Open-source clones such as TexasSolver expose `set_use_isomorphism 1`, which again means suit isomorphism. — [TexasSolver GitHub](https://github.com/Textcat/TexasSolver)
- GTOpen (local, read-only): grepping for equivalent-river / runout-merge / GameShrink / lossless-abstraction terms
  across its crates and research notes finds only a `use_isomorphism` flag for future-card suit isomorphism. One note
  says its sampled preflop "does not yet combine strategically equivalent suit relabelings"
  (`GTOpen/research/preflop-evolution/blind-defense-20260922/SAMPLED-POKER-INTEGRATION.md:65`). There is no
  rank-equivalence merge. robopoker's river abstraction is "equity bands", which is lossy blueprint bucketing
  (`robopoker/crates/rosetta/README.md:7`).
- Theta (local): `iso_mirrors` (tree.rs ~L1276) is postflop-solver's rule. Since 2026-12 it also handles paired and
  trips boards (`tests/iso_paired.rs`) and keeps cards with different runout menus apart (`tests/runout_menus.rs`).
  `rivers.rs` (2026-12-19) shares the river subtree *shape* across river cards. Regrets, showdown tables and blocked
  hands stay per card, and the result is bit-identical to the unshared tree.

### Inferences
- The lossy commercial analogue of runout merging is not merging but *subsetting*: Pio/GTO+ style "flop subsets" for
  aggregate reports, and depth-limited or neural continuation, as in GTO Wizard AI and Theta's leaf nets. I did not
  find GTO+ or GTO Wizard documentation of any runout-equivalence merge. That is absence of evidence from
  documentation, not proof.

### Gaps
- PioSOLVER 2.x/3.x, GTO+ and GTO Wizard internals are closed, and I found no current documentation of their
  turn/river reductions. The UPI default I cite is from 2015.

## 4. How often would rank-equivalent rivers occur? Expected gain, cost, risk for Theta

### Takeaway
I found no published estimate. Reasoning from hold'em structure: exactly equivalent rivers beyond suit isomorphism
almost never occur with realistic ranges. The large, real opportunity is near-equivalence: river cards of the same
rank in a suit that cannot make a flush ("flush-irrelevant" suits). On a rainbow turn, all 48 rivers collapse to about
13 rank groups (≈3.7×). On a turn with one two-suited suit (e.g. Kh7h2c5s), rivers of the other three suits collapse
by rank. Suit isomorphism gives *nothing* on most of these boards. These merges are near-lossless (error only from card
removal and suit-dependent reach), not exact.

### Cited Findings
- No published frequency estimate found (searched for river rank equivalence, lossless runout merging and
  equivalent-river terms). Fu et al.'s river class counts (2.4 billion under suit isomorphism) show how little suit
  isomorphism alone compresses hold'em rivers. — [arXiv 2403.11486](https://arxiv.org/html/2403.11486v3)
- Theta's suit isomorphism requires two suits to have *identical board rank sets* and suit-symmetric ranges
  (`iso_mirrors`, tree.rs). So on a rainbow turn like Kh7d2c5s, where every suit holds a different rank, it merges no
  river. — local code, `crates/theta-postflop/src/tree.rs`

### Inferences (my reasoning; no source)
- **Why exact rank-equivalence fails.** River card r pairs every live combo holding its rank, and it completes or
  blocks particular straights. For river ranks R ≠ R′ to give the same showdown ordering among combos live in both,
  no live combo with non-zero reach can hold R or R′, and their straight roles must match. Wide realistic ranges
  hold every rank, so this is essentially never true. Low-card examples also fail on straights: on K-7-2-5, a 3
  completes A4 and 46, while a 4 completes A3 and 36. Even if the river showdown matched, a lossless merge inside a
  CFR solve also needs the entering reaches to match combo for combo on every iteration. Reaches come from turn
  strategies that treat 8x and 9x differently, so exact equality holds only at zero reach.
- **Why same-rank, flush-irrelevant-suit rivers nearly match.** A suit can produce a river flush only if the turn
  board already holds ≥2 cards of it. For river cards of the same rank in suits with ≤1 board card, hand values on the
  river depend only on ranks, so the showdown orderings agree under a suit relabelling. What differs:
  1. Which combos the river card blocks (e.g. the 8c-x combos vs the 8d-x combos).
  2. Combos whose relabelled twin collides with a board card (e.g. on Kh7h2c5s, swapping c↔s maps 5c-x to 5s-x,
     which is dead because 5s is on the board).
  3. Suit-dependent reach from earlier streets (backdoor flush draws on the flop and turn make Ah9h and Ac9c reach
     the river with different weights).
  All three are small, and they are exactly the "reward error" and "chance error" terms of Kroer–Sandholm.
- **Rough coverage.** P(rainbow flop) = 39/51 × 26/50 ≈ 0.40, and P(rainbow turn | rainbow flop) = 13/49 ≈ 0.27, so
  ≈10.6% of turns are rainbow. Those get ~48 → ~13 river solves (≈3.7× less river work). Turns with exactly one
  two-suited suit and two singleton suits (the most common texture) keep the two-suited suit's ~11 rivers separate
  and group the other ~35–37 by rank into ~13. That is ~48 → ~24 (≈2×). Monotone or three-flush turns already get
  some suit isomorphism. These are counting estimates, not measurements.
- **Expected gain for Theta.** River subtrees dominate flop-solve memory and time; `rivers.rs` notes that 1.45 GB of
  river node metadata exists on Ks7d2c. A true merge would cut river regret storage and river walk time by roughly
  2–3.7× on the boards above. But Theta's error targets are GTO-Wizard-exact, so any merge must be gated by a measured
  ε. Warm-start sharing gets part of the speed (fewer river iterations) with no accuracy risk.
- **Cost.**
  - Merge version: a suit-relabelling map per (turn line, river group), using the machinery `iso_mirrors` and
    `sync_isomorphic` already have plus handling for the dead twins. A per-line ε check from current reaches. The UI,
    locks and GPU flattening must handle merged rivers: expand them, as locks and CubeCL do for suit isomorphism
    (`expand_isomorphic`, `unshare_rivers`), or read them through a hand map, as the Metal kernels do.
  - Warm-start version: much cheaper; reuse the warm-start path.
- **Accuracy risk.** The merge is lossy. River strategies for blocker-sensitive combos, which are the bluff-catchers
  and bluffs that depend on exactly the removed card, are where the error concentrates. Studying those combos is the
  point of a study solver, so a merged tree could misstate exactly the frequencies users look at. Recommend the merge
  only as an opt-in "fast/approximate" mode, or in leaf-net data generation (where it trades small label noise for
  roughly 2–3.7× more river data per CPU hour). Use the warm-start variant for exact solves.
- **Exact sub-case worth checking.** On boards where suit isomorphism fails *only* because of range asymmetry, or
  because of a dead-twin collision with zero reach, a check on the actual reaches ("is ε exactly 0?") could merge
  losslessly. The frequency is unknown; it needs measurement on Theta's spot set.

### Gaps
- There is no measurement yet of ε (the reach-weighted card-removal discrepancy) on real Theta solves. The next step
  would be an instrumented solve: for each turn line, compare converged river strategies across same-rank
  flush-irrelevant rivers (exploitability or strategy L1) to see whether the error is negligible at GTOW-level
  tolerances.
- I found no published count of the textures listed above weighted by realistic flop frequencies or ranges. The
  coverage figures above are uniform-deal counting only.
