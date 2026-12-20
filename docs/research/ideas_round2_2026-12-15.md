# Ideas round 2: practitioners, products, missed literature and a brainstorm (2026-12-15)

Round 2 of theta's research survey. Round 1 ([methods_2026-12-15.md](methods_2026-12-15.md)) covered academic solver
methods: CFR variants and schedules, warm starts, LBR / AIVAT, river sampling, 3-way memory, RNR / DBR / constrained
CFR, neural methods, and ideas N1–N9 with experiments E6–E21. This round looks wider:
- what players and coaches ask of solvers;
- what commercial tools shipped in 2024–2026;
- published work that round 1 did not cover;
- a brainstorm of ideas specific to theta.

It is for gathering ideas only. Nothing here changes code, and no experiment is scheduled (Kevin, 2026-12-15). Each idea
gets a one-line "test later" rather than an experiment design.

**Labels:**
- **[V]**: verified in the source. The page, abstract or changelog was read during this research.
- **[S]**: seen only in a search-result snippet or a third-party summary. Not verified; treat it as a lead.
- **[T]**: a fact about theta, from this repository (README, docs, `results/`).
- **[R]**: my own reasoning. Every [R] number is a guess for ranking, not a measurement.

**How the sources were read.** Three research passes ran on 2026-12-15 (practitioners, products, literature). They
fetched pages and labelled each fact [V] or [S] as they went. I carry those labels over and did not re-read every
page myself. Access gaps:
- **Reddit** refused automated fetching and search, so this note has no Reddit voices.
- **Two Plus Two** pages returned 403, so every 2+2 item is [S]. Many 2+2 threads that came up predate 2022.
- **GTO Wizard's feedback board** (nolt.io) and **gtolab.com** returned 403.
- **rocketsolver.com** is a parked domain; I found no current product by that name.
- **TexasSolver's** GitHub repository (bupticybee/TexasSolver) returns 404.

Opening Reddit and 2+2 in a normal browser would fill the biggest gap in §2.

**Public repository.** theta is AGPL and public, so this note names no player data, results or private leaks. Where an
idea is aimed at "an MTT regular", Kevin is the intended user.

---

## 1. Executive summary: the 10 best new items for Kevin, by value per effort

Value is for a strong MTT player who owns theta and studies ICM, final tables, satellites and bounties. Effort: **S** is
about a day or less, **M** a few days, **L** a week or more [R]. Each item points to its idea in §5.

| # | Item | Why it ranks here | Closest existing thing | Effort |
|---|---|---|---|---|
| 1 | **Simplify with a price tag** (I1): one size, purified or thresholded strategies, each shown with its exact EV loss against the full solve, per node and for the whole tree | Mixed strategies that can't be played are the most common complaint (§2.1). theta's exact solver plus best response can price a simplification exactly, where most tools only assert that it is "close" | GTO Wizard Single Size / Simplified solutions [V]; purification and thresholding (Ganzfried, Sandholm & Waugh 2012) [S] | S–M |
| 2 | **Break-time table packs, solved locally** (I20): from table stacks, payouts and players left, solve every seat's spots for each button position under MTT ICM and save them as one pack | Cloud tools cap runs or rate-limit bulk reads, and a block mid-tournament is costly [R]. theta has MTT ICM, presets and a solve cache [T], and its own To do already lists a batch runner | GTO Wizard's preflop ICM from a hand history or tournament ID [V] | M |
| 3 | **Range-painting trainer graded by exact best response** (I8): the player paints a whole range for a node, and theta scores it by the EV it loses against a best-responding opponent | It drills range construction, not single hands, and the grade is exact. Commercial trainers grade single decisions [V]. The "predict, then compare" workflow is common advice (§2.11) | Jurojin's free range builder (PokerNews, Oct 2025) [V]; GTO Wizard and Pio trainers grade hands [V] | S–M |
| 4 | **Spaced repetition of your own mistakes** (I9): every graded mistake from My hands, Quiz and Play becomes a card, scheduled by an FSRS-style memory model and weighted by EV at stake | Spacing beats massed practice in a meta-analysis (g = 0.74) [S]. theta already grades decisions in three places [T]; nothing schedules them | GTO Gecko brings missed hands back in later drills [V]; Anki decks of ranges (2+2) [S] | S |
| 5 | **Shrink thin VAULT stats toward the population** (I13): empirical-Bayes (hierarchical) estimates instead of a hard `min_n` cut-off | Answers the README To do item "raise `min_n`" with a principled method. A player with 12 hands in a spot gets a blend of his count and the pool, with an interval. This is the sports-analytics answer to small samples (Efron–Morris) | HRC LineEV player stats [V]; GTO Wizard Player Profiles [V] | S |
| 6 | **ICM-vs-ChipEV twin view** (I15): every ICM solve has a ChipEV twin; theta shows the difference grid per hand, the risk premium per seat, and which hands changed action | Running the ChipEV twin of every ICM spot is a core habit of ICM study. GTO Lab's Compare Strats and GTO Wizard's ICM-vs-chipEV comparison show that players want it [S/V]. theta has every payout model [T] but no diff view | GTO Lab Compare Strats [S]; HRC "Change Equity Model" (2026-12-14 beta) [V] | S |
| 7 | **Hand history to tournament spot** (I16): import a tournament hand, look up or ask for payouts, rebuild the field, and grade deeper preflop decisions (not only ≤15bb push/fold) under MTT ICM | My hands grades preflop only up to `max_push_bb` (default 15) with payouts passed by hand [T]. An open GTOpen request asks for exactly this [V] | GTO Wizard's hand-history tournament import with payout lookup (Oct 2026) [V]; GTOpen issue #216 [V] | M |
| 8 | **Stack-off thresholds for covered vs covering** (I17): per depth and board class, the weakest hand class that gets all-in in single-raised and 3-bet pots, under ChipEV vs ICM, covered vs covering | Postflop stack-offs with medium hands at 20–50bb are a common and expensive MTT leak [R]. A one-page threshold table is what a player can remember | Course material on ICM postflop (practitioner) [R]; GTO Wizard multiway ICM postflop [S] | M (compute-heavy, low code) |
| 9 | **ICM deal calculator using theta's better models** (I19): price a chop at a final table with ICM, FGS and the continuation model, side by side | Real money at every deep run. theta's continuation model beat ICM and FGS when evaluated in that model (E1) [T]. Deal tools mostly use plain ICM [R] | GTO Wizard final-table deal detection (Oct 2026) [V]; ICM chop calculators [R] | S |
| 10 | **"Explain this node" for agents** (I27): one operation that returns structured, already computed facts (range and nut advantage, WHY split, simplification cost, the EV gap to the next action) for an LLM to narrate | LLMs misread pots and stacks and invent draws when they compute the numbers themselves (Nate Silver, 2025) [V]. Solver-backed narration beats the LLM alone (ToolPoker, ICLR 2026) [V]. theta is already an MCP server [T] | DTO's OpenAI coach, Gecko's "Why this play?", Octopi's "Ask George" [V/S]; poker-mcp (TexasSolver over MCP) [V] | S |

**Next in line:**
- Turn and river aggregate reports (I5).
- Rule extraction: a node's strategy as a short decision tree with the EV cost of following it (I2).
- Study priority by EV at stake (I10).
- Confidence-gated exploits from VAULT models (I14, an extension of round 1's N6 / E16).

**Bolder bets, if theta goes public:**
- Pool bots for Play vs theta (I22).
- A 3-handed ICM Play mode (I23).
- A Maia-style model of how a player at a given level errs (I29).
- Final-table endgame tablebases (I31).

---

## 2. What practitioners want

Themes are ranked by how often they came up in the sources read. Quotes are a few words at most, and attributed.

### 2.1 Mixed strategies are unplayable, so players simplify (most frequent)

- Phil Galfond argues that most of the money comes from exploits, and a simpler base strategy frees attention for reads.
  He accepts the small theoretical cost ("take that EV loss every day") [V]. Source: philgalfond.com, "Simplify your
  strategy".
- PokerNews (Oct 2025) describes solver output as "walls of numbers and colors". Jurojin's free range builder makes
  anything played more than half the time a pure action [V].
- On 2+2, players describe node-locking a simplified "human solution", comparing its EV with the full one, and removing
  low-frequency options. Chart memorisers round an 80 % play up to 100 % [S].
- GTO Wizard sells "Simplified" and later AI "Single Size" solutions for ease of learning. The launch post gives
  exploitability numbers but no EV loss for the simplification itself [V].
- On Hacker News (Jul 2024), several commenters say humans can't execute mixed strategies [V].

**Takeaway [R]:** players want a simplification and an honest price for it. theta can compute both exactly (I1, I2, I3).

### 2.2 Node locking is valued but awkward, and one node isn't an opponent

- In postflop-solver issue #12, a user calls node locking and smaller saves "the most valuable practical use-cases" [V].
- The Desktop Postflop maintainer replied that locking is hard to use, and that the solver re-adjusts the unlocked
  nodes in ways unlike real play (discussion #13) [V].
- David Sklansky (Card Player, Apr 2024): outside the locked node, the solver still treats the opponent as an expert
  [V].
- Barry Carter (PokerStrategy): after the lock the solver "course correct[s]", while real leaks repeat street after
  street. He advises using results as broad heuristics [V].
- GTO Wizard's Player Profiles are marketed on the idea that "real exploits are global" (PokerNews) [V].
- Requests: lock every turn card at once (postflop-lab #20) [V]; RocketSolver locks only the first street [S].

**Takeaway [T/R]:** theta already has whole-player model locks, trust the read and least-exploitable fits [T]. The gap
is evidence: confidence intervals, shrinkage and showdown bias (I13, I14).

### 2.3 Multiway is wanted, and seen as abstracted or impossible

- Hacker News threads (2024, 2026) doubt that 6-max and 9-max can be "solved", and note that multiplayer equilibria are
  not unique [V].
- GTO Wizard's multiway preflop launch (Feb 2026) criticises static preflop charts and RAM-hungry desktop solvers. Its
  postflop multiway stops at 3 players [V].
- GTO Wizard users ask for extra flatters (a third caller). A reply notes that the tree grows "much much larger" [S].
- On 2+2, players fall back on CardRunnersEV-style simulations and heads-up study [S].

**Takeaway [T/R]:** theta's exact 3-way river and turn, with per-player gain reported [T], is a credible "honest
multiway". The study gap is turning it into heuristics (I6).

### 2.4 Tournament gaps: postflop ICM, bounties, satellites

- An ICM study thread on 2+2 (around 2024): GTO Wizard's ICM drills were preflop only, with postflop in chipEV [S].
  GTO Wizard has since added multiway ICM postflop (Aug 2026) [S].
- HRC users report that the stable postflop model checks the hand down (overvaluing weaker ranges) and that the beta
  is heavily abstracted. They ask for a "sitting out" player and for other tables' stacks in bb [S].
- HRC assumes the field's average bounty equals the active table's; an override was promised [S].
- ICMIZER users asked for target-stack (milestone) satellite maths. Its TrueBounty model stops at 100 players left [S].
- postflop-solver users hacked ICM in themselves, with payoffs exported from HRC (issue #28) [V].
- GTOpen issue #216: an MTT player wants tournament hands checked against ICM preflop instead of being rejected [V].

**Takeaway [T]:** theta already covers most of this: postflop ICM, PKO, mystery, milestone satellites and MTT ICM over
the field. The gaps are workflow: hand to spot (I16), twin views (I15), thresholds (I17) and deals (I19).

### 2.5 Theory doesn't transfer straight to the pool

- Galfond, and the Upswing episode "solver strategies that suck in real life", give examples such as flatting weak
  players in the blinds [V/S].
- Hacker News (2024): least exploitable doesn't mean most profitable [V].
- A Desktop Postflop request asks to let the solver play itself to produce frequencies to compare with mass data (#18)
  [V].
- A PokerNews summary says mass data analysis is reportedly banned on GGPoker [S]. This matters for where population
  data comes from (I13, and the ethics note in §4.8).

### 2.6 Cost and access

- Solver prices are a barrier: "entry price is so high" (postflop-solver discussion #18) [V]; "overpriced" (Hacker
  News 2026) [V].
- GTO Wizard plans run from $49 to $279 a month early bird (Mar 2026), and preflop ICM sits in the Ultra tier [V/S].
- Pio is Windows only; Mac users run it in Parallels and lose RAM to the VM [S].

**Takeaway [T/R]:** theta is free, native on Mac and Linux, and runs locally. That is its pitch. Keep it frictionless
(signed builds, one binary) [T].

### 2.7 Cloud vs local

- Cloud libraries are convenient but "you can't nodelock, use different ranges, different betsizes and resolve" (2+2)
  [S].
- Locally, RAM is the limit: GTOpen #78 reports over 100 GB of state for deep heads-up trees; Desktop Postflop has GPU
  requests (#7) [V].

### 2.8 Mac and platform support

- Desktop Postflop's most-discussed issue is cross-platform support: no macOS binaries because the app is unsigned (#1)
  [V].
- Pio has no Mac version [S].

theta builds on all three systems [T]. Signing and notarising the Mac app is still listed as "unsigned builds" in USAGE
[T].

### 2.9 Tree building and bet-size choice are tedious

- 2+2 advice: one flop size, two on the turn and river, sizes at least 2× apart, drop sizes the solver barely uses [S].
- Desktop Postflop issue #34: "Only a single constant size bet is supported" [V].
- GTO Wizard's Dynamic Sizing exists because users want the size picked for them [S].

**Takeaway:** theta has best-size sweeps in reports [T] and round 1's N3 (the bet-size gradient). The missing piece is
a "build me a good small tree" assistant (I4).

### 2.10 Saving, libraries, export, aggregates

- Users ask to save results, export CSV and import later: Desktop Postflop #8, WASM Postflop #4/#5/#10/#17,
  postflop-solver #46 ("would pay" for CSV export) [V].
- Pio's aggregate reports need a full flop script, and a subset can't be cut from a bigger run [S].
- Postflop Lab's first features were a solution library, batch reports with CSV, and re-solving subgames [V].

theta has saves, CSV and flop reports [T]. Turn and river aggregates are the gap (I5).

### 2.11 Drilling and memorising

- 2+2 threads: Anki decks for 20–30 ranges, an open-source "Memorize Preflop" trainer, and warnings against
  memorising without understanding [S].
- An MTT player (2015, older than the window) called ICMIZER's lack of a quiz mode a deal-breaker [V].
- Requests on open solvers: a trainer (postflop-solver #32) and "play against GTO" (Desktop Postflop #9) [V].

### 2.12 Too hard to learn; wish for explanations

- "I wish I had a clue how to use this" (postflop-solver #38, title) [V].
- Hacker News (2026): solvers are "burdensome for amateurs"; NovaSolver is described as a conversational layer over a
  classic solver [V].
- Nate Silver (May 2025): ChatGPT miscounted pots, lost track of stacks and invented a flush draw [V].
- poker-mcp (Jun 2026) wraps TexasSolver as an MCP server [V]. It is the only MCP precedent found.

### 2.13 Trust and verification

- Users ask for exploitability numbers (Hacker News 2026) [V].
- Toy-game correctness disputes: Desktop Postflop #27 (11 comments) [V].
- GTOpen correctness bugs: all-in stalls convergence (#1), unused isomorphism on paired flops (#122), and an equity
  table diagonal that isn't exactly 0.5 (#123) [V].

theta's cross-checks against HRC fixtures and postflop-solver [T] are a selling point worth surfacing to users (I28).

---

## 3. Product feature matrix: theta vs the field (December 2026)

Key:
- **Y**: has it.
- **P**: partly.
- **N**: no, or nothing found.
- **?**: not checked.

theta's column is [T]. Other columns are [V] unless marked [S]; sources are in §6. "N" for a commercial product means
"not found on the pages read", not "proven absent".

| Feature | theta | GTO Wizard | HRC 4.x | Pio 3 | GTO+ | ICMIZER 4 / Postflopizer | Deepsolver | Octopi / GTO Lab | Mobile (DTO, Gecko, Postflop+) |
|---|---|---|---|---|---|---|---|---|---|
| Multiway preflop under ICM | Y | Y (≤9, Sep 2026) | Y | N (HU preflop in Edge) | N | Y | N (library) | Library [S] | Library |
| KO / PKO / mystery bounties | Y | Y | Y (PKO) | N | N | Y | N | Y [S] | ? |
| Satellites, milestone target | Y | Y (satellites) | Y (milestone, Dec 2026 beta) | N | N | ? | N | ? | ? |
| FGS / future-hands model | Y, plus continuation | ? | Y | N | N | Y (trainer) | N | ? | ? |
| Exact heads-up postflop | Y | Neural ("AI") | Bucketed | Y | Y | Y (Postflopizer) [S] | Neural | N | Gecko neural |
| 3-way postflop | P (exact river, turn, small flops) | Y (neural, with ICM) | Abstracted | N | N | N | N | N | Gecko 3-player |
| Postflop ICM | Y | Y | Abstracted | N | N | Y (Postflopizer, 2024) [S] | N | ? | Gecko (training) |
| Node / frequency locking | Y (incl. least-exploitable fit) | Y (2.0; PLO least-exploitable) | Y (frequency) | Y | Y | ? | Y | N | Gecko |
| Whole-player models / profiles | Y (VAULT-measured, trust) | Y (8 presets + custom) | P (LineEV stats) | N | N | N | N | N | N |
| Simplified / single-size solutions with EV loss | N | Y (AI Single Size; no EV-loss figure seen) | N | N | N | N | N | N | N |
| Automatic size choice | P (best-size sweep) | Y (Dynamic Sizing) | N | N | N | N | "Smart Tree Builder" | N | N |
| Aggregate flop reports | Y (13–1,755 flops) | Y (paid credits) | N | Y (3.9 UI) | Y | N | Y | Y [S] | N |
| Turn / river aggregates | P ("Turn cards" view) | ? | N | ? | Y (turn/river navigation) | N | Y (runout reports) | N | N |
| Trainer graded by EV loss | P (Quiz) | Y (drills, 4 tables, stats) | N | Y (3.6) | Y (v1.9.4) | Y (adaptive) | Y | Y (Drills) | Y |
| Spaced repetition / adaptive drilling | N | N | N | N | N | Adaptive difficulty | N | N | Gecko (missed hands return) |
| Hand-history review with EV loss | Y (My hands; deep preflop not graded) | Y (Analyzer 2.0) | N | N | N | Y (preflop) | N | Y (Vault pro hands) [S] | DTO [S] |
| Your stats vs theory | Y (on graded decisions) | Y (GTO Reports, cash only) | Y (LineEV) | N | N | N | N | Leak analytics [S] | Gecko leak email |
| Tournament spot from a hand history (payout lookup) | P (manual payouts) | Y (tournament ID, presets) | P | N | N | ? | N | N | N |
| Change payout model without rebuilding | ? | ICM vs cEV compare | Y (Dec 2026 beta) | N | N | ? | N | GTO Lab Compare Strats [S] | N |
| Self-play synthetic hand histories | P (Play writes histories) | N | Y | N | Y (AutoPlay) | N | N | N | N |
| Play vs the bot | Y (HU, 10–200bb) | Y (Play Mode, PokerArena) [S] | N | N | N | N | N | N | Gecko |
| LLM explanations | P (via MCP; nothing built in) | N (request only) | N | N | N | N | N | "Ask George" [S] | DTO, Gecko |
| Agent API / MCP | Y (every operation) | Public benchmark API [S] | Scripting API | Scripting (UPI) | Scripting | N | N | N | N |
| PLO | N | Y (May 2026) | N | N | N | N | In development | N | N |
| Big pre-solved library | P (cache, saves) | Y | N | N | N | N | Preflop library | Y | Y |
| Local, open source | Y (AGPL) | N (cloud) | Local, closed | Local, closed | Local, closed | Local, closed | N (cloud) | N (cloud) | N |
| Native macOS | Y | Web | Y (Java) | N | N | Y | Web | Web | iOS (Gecko on macOS) |
| Rare-line refinement (QRE or similar) | N | QRE claimed (Apr 2025) [S] | N | 3.12: "rarely reached lines" | N | N | N | N | N |
| ICM deal (chop) evaluation | Not found in docs | Deal detection (Oct 2026) | ? | N | N | ? | N | ? | ? |
| Card bunching | Y | ? | ? | N | N | Y (ICMIZER 4) | N | ? | ? |

**Reading the matrix [R]:**
- theta is already ahead on payout models (milestone, continuation, FGS), on exact multiway and on agent access.
- It is behind on four things:
  1. learning tools (simplification, spaced drilling, range trainers);
  2. tournament workflow (hand to spot, twin views, deals);
  3. turn and river aggregates;
  4. PLO.
- The first two are cheap, because the solver parts exist.

---

## 4. Published work round 1 missed

Round 1 covered CFR variants, warm starts, LBR / AIVAT, RNR / DBR / constrained CFR, subgame solving, neural bots, ICM
Out!, Roberts, Kim's ICM validation and GPU-CFR. These are new.

### 4.1 Strategy simplification and human-playable strategies

- **Purification and thresholding** (Ganzfried, Sandholm & Waugh, AAMAS 2012) [S]:
  - Purification plays the most likely action with probability 1; thresholding zeroes small probabilities and
    renormalises the rest.
  - Both helped against full strategies in their tests.
  - A later caution (Tartanian7): thresholding penalises finely split bet sizes, so group similar sizes first.
- **Commitment to sparse strategies** (Afiouni, Černý, Ling & Kroer, AAAI 2025, arXiv:2412.14337) [V]:
  - Computes the best strategy with at most k actions in its support.
  - The best support can change sharply as k grows, so greedy pruning is unreliable.
  - Small supports kept more than 90 % of the Nash value in their experiments.
- **GTO Wizard, "Dynamic Sizing Benchmarks"** (Aug 2023) [V]:
  - On 500 heads-up 100bb river spots against an 8-size tree, one size per spot lost about 0.30 % of the pot.
  - The automatic picker was within 0.05 % of the best fixed size.
  - These are vendor numbers, but they set a target for I1 and I4.
- **Automated action abstraction:**
  - Hawkin, Holte & Szafron, AAAI 2011 and 2012 [S].
  - Kroer & Sandholm, "Discretization of continuous action spaces", AAMAS 2015 [S].
  - RL-CFR (arXiv:2403.04344, 2024) [V].
  - Martin & Sandholm's incremental support adjustment (arXiv:2406.08683) [V].
  - Together, the theory behind "best k sizes".
- **Pseudo-harmonic action translation** (Ganzfried & Sandholm, IJCAI 2013) [S]. The standard map from an off-tree bet
  onto tree sizes. Play maps preflop off-tree raises by the nearest log ratio [T]; this is a better-founded option.

**Usable for theta [R]:** a simplify pass (threshold after grouping, then repair with a short constrained re-solve), an
exact EV-loss report, and k-sparse supports as the principled version (I1, I3).

### 4.2 Interpretability

- **Bertsimas & Paskov, "World-class interpretable poker"** (Machine Learning, 2022) [V]: optimal decision trees over a
  small, readable feature set, inside CFR self-play. The resulting heads-up no-limit agent beats Slumbot. It is the
  closest prior art for rule extraction.
- **Ganzfried & Yusuf, "Computing human-understandable strategies"** (arXiv:1612.06340) [V], and **Ganzfried &
  Chiswick, "Most important fundamental rule of poker strategy"** (arXiv:1906.09895) [V]: learn rules from equilibria of
  many small games.
- **Schut et al., concept discovery in AlphaZero** (arXiv:2310.16410; PNAS 2025) [S]: concepts extracted from the
  engine and filtered for teachability. Grandmasters improved on prototype positions after studying them.
- **ToolPoker** (Lin et al., ICLR 2026, arXiv:2602.00528) [V]: LLMs alone reason poorly about poker; with a solver
  called as a tool and the LLM writing the explanation, both play and explanations improve.
- **PokerSkill** (arXiv:2605.30094, May 2026) [V]: an expert rule library retrieved by a deterministic engine
  constrains the LLM; reported to lose about 57–87 mbb per hand to GTO Wizard.

**Usable [R]:** rule extraction with an EV price (I2); an "explain" operation that feeds the LLM facts, not a solver to
call blind (I27); a rule library as a study artefact (I3).

### 4.3 Teaching, curriculum, spaced repetition

- **Superhuman AI improved human Go decisions** (Shin et al., PNAS 2023) [S]: decision quality of 5.8 million
  professional moves was flat for decades and rose after AlphaGo, alongside more novel moves. Engine study can raise
  human skill.
- **Maia** (McIlroy-Young et al., KDD 2020) [S]: models what a player of a given strength would play, and predicts
  blunders.
- **Spacing meta-analysis** (Latimier, Peyre & Ramus, Educ. Psych. Review 2021) [S]: spaced retrieval beats massed
  retrieval (g = 0.74), and expanding gaps are no better than uniform ones.
- **Half-life regression** (Settles & Meeder, ACL 2016) [S] and **a stochastic-shortest-path scheduler fitted on 220
  million reviews** (Ye, Su & Cao, KDD 2022) [S], the research line behind Anki's FSRS.
- I found no intelligent tutoring system built for poker.

**Usable [R]:** FSRS-style scheduling of graded spots (I9); a Maia-style "mistake model" (I29); "novelty" spots that
show where theory differs most from habit (I11).

### 4.4 Exploiting from limited data

- **Bayes' Bluff** (Southey et al., UAI 2005) [S]: a posterior over opponent strategies, and how to respond to it.
- **Safe opponent exploitation** (Ganzfried & Sandholm, TEAC 2015) [S]: risk only what you have already won above the
  game value.
- **Online implicit agent modelling** (Bard et al., AAMAS 2013) [S]: pick among a portfolio of precomputed responses by
  their measured results, instead of modelling the opponent's actions.
- **Safe opponent-exploitation subgame refinement** (Liu et al., NeurIPS 2022) [V] and **OX-Search** (Ge et al., ICML
  2024) [S].
- **Consistent opponent modelling** (Ganzfried, arXiv:2508.17671) [V]: existing methods do not converge to a fixed
  opponent's true strategy even with unlimited data; a convex-program fix.
- **Confidence-scheduled restricted responses** (Li & Huang, arXiv:2607.28520, Jul 2026) [V]: exploit only once a
  deviation is statistically distinguishable from equilibrium, and commit only within a loss budget checked by full
  best response.
- **Showdown censoring** (Guo, arXiv:2608.09954, 2026) [V]: folded hands are never shown, so showdown data are missing
  not at random and naive confidence intervals can fail.
- **"When not to exploit"** (arXiv:2612.08993, Dec 2026) [V]: memory helps against static styles, not adaptive ones;
  LLM agents misjudge when to exploit.

**Usable [R]:** extends round 1's N6 and E16. Add confidence gates and a loss budget (I14), and correct for showdown bias
when VAULT data infer hand ranges (I14).

### 4.5 Population tendencies, hand-history corpora, LLMs

- **PHH format** (Kim, IEEE CoG 2024, arXiv:2312.11753) [S] and **Kim's PHH dataset** on Zenodo (CC BY 4.0, v4 Nov
  2026) [V]:
  - ACPC hands, about 36 million anonymised online no-limit hold'em hands from 2009 (a snippet said 21.6 million; the
    page said about 36 million), and 10,000 Pluribus hands.
  - A public population prior. It is old cash data, not MTT data.
- **Persistence of performance** (Potter van Loon et al., PLOS ONE 2015) [S]: skill outweighs luck after roughly 1,500
  hands, measured on 456 million player-hand observations.
- **Player clustering:** Teófilo & Reis (arXiv:1301.5943) [S], seven player types from move clusters; van der Kleij's
  MSc thesis (2010) [S].
- **LLMs on hands:**
  - PokerBench (AAAI 2025) [S].
  - PokerGPT (arXiv:2401.06781) [S].
  - SpinGPT (ACG 2025) [V]: matched the solver's action 78 % of the time; +13.4 ± 12.9 bb/100 against Slumbot.
  - Yi & Yi, "Beyond GTO" (arXiv:2509.23747) [V].

**Usable [R]:**
- PHH import and export for interchange (I26).
- Player types as a mixture model fitted to VAULT (I13).
- A public prior for shrinkage when the population sample is thin (I13).

### 4.6 ICM beyond Malmuth–Harville, as used in practice

- **FGS** (credited to Helmuth Melcher of HRC [S]; ICMIZER's explanation [V]): value each outcome by playing the next
  hand at Nash with the blinds moved, then apply ICM. theta has FGS [T].
- **GTO Wizard, "Theoretical breakthroughs in ICM"** (Jul 2024) [V]:
  - Claims exact large-field ICM by an undisclosed method.
  - ChipEV play loses about 10 % of a buy-in on the flop against ICM-optimal play at bubbles and final tables, up to
    30 % in 3-bet pots. Vendor numbers.
  - Proposes chip-scaled tournament equity (CSTE) as a normalised unit.
- **Bounty models** (GTO Wizard): future bounties valued proportionally (chip share times the bounty pool left);
  immediate knockout value on the flop and turn from a network, exact on the river [S].
- **Diaconis & Ethier, "Gambler's ruin and the ICM"** (arXiv:2011.07610) [V]: exact elimination-order probabilities for
  3 players; ICM approximates them poorly, and a regression adjustment helps.
- **Dependent Chip Model** (Besalú, arXiv:2102.07738) [V]: gives more equity to top finishers than ICM.
- **ICM and risk aversion** (Gilbert, arXiv:0911.3100) [S]: on World Poker Tour final tables, ICM overvalued short
  stacks and undervalued big ones.
- **"Weitzman" model:** HRC lists it, but no primary description was found. Don't describe it without a source.
- **Satellites:** only practitioner work (Carter, O'Kearney) [S]: chips above the seat line are worth almost nothing.

**Usable [R]:**
- Offer Diaconis–Ethier or DCM as an "ICM sensitivity" check beside theta's continuation model (I18).
- Express results in CSTE-like units for comparability (I15).
- Empirical risk preferences (I21).

### 4.7 Variants

- **Heads-up limit hold'em is essentially solved** (Bowling et al., Science 2015) [S]: CFR+ on 4,800 CPUs for 68 days.
- **Hand isomorphism** (Waugh 2013) [S] and **potential-aware imperfect-recall abstraction with earth mover's distance**
  (Ganzfried & Sandholm, AAAI 2014) [S]: the core tools for 4-card games.
- **PLO Mastermind, "The challenges of solving PLO"** [V]:
  - 270,725 PLO4 and 2,598,960 PLO5 starting hands; abstraction is unavoidable.
  - Single combos give outlier results, so study groups of hands.
- No peer-reviewed PLO or short-deck abstraction paper was found.
- **Commercial:** GTO Wizard PLO (neural, May 2026) [V]; Pio 3.12 added 6-Plus Hold'em (short deck) [V].

**Transfers from theta [R]:**
- Exact postflop kernels, isomorphism, CFR tuning, ICM and models transfer as they are.
- Preflop does not transfer: 270k hands instead of 169 classes needs bucketing.
- A heads-up PLO river or turn solver is the cheapest entry. Low priority for an NLHE MTT player.

### 4.8 Real-time assistance: the boundary

- Sites ban real-time assistance and detect it. PokerStars reports catching more than 95 % proactively (PokerNews 2020)
  [S].
- GTO Wizard's Fair Play Check helps operators find bots and RTA. GGPoker blocked 31 accounts with its help (Feb 2025)
  [S].
- Academic bot detection is thin and industry detection is proprietary [S].

theta's stance is already explicit: study and sparring only, no site connectors, no overlay, no reading live tables, no
bot for real-money play ([play.md](../reference/play.md), [models.md](../reference/models.md)) [T]. **Every idea below
stays inside that line.** In particular:
- Break-time packs (I20) are prepared between sessions or on a scheduled break, like printed charts. They are never fed
  live from a running table.
- Pool bots (I22) play only inside Play vs theta.

---

## 5. Our ideas (I1–I34)

Each idea gives what it is, why it might matter, how to test it later (one line), and the closest product feature or
paper. Effort is S / M / L [R]. Round 1 items are referenced by ID (N1–N9, E6–E21) and not repeated.

### Study output people can use

**I1. Simplify with a price tag.** (S–M)
- **What:** for any solved tree, offer simplifications:
  - one size per node;
  - purify (most-played action);
  - threshold below x % after grouping close sizes;
  - "round to 0 / 50 / 100".
- Then re-solve the opponent's best response (or a short constrained re-solve), and report the EV loss per node and
  for the whole tree, in bb and % of the pot.
- **Why:** the top practitioner wish (§2.1). theta prices it exactly where others assert it [R].
- **Test later:** on the 13 report flops, compare the one-size EV loss with GTO Wizard's published ~0.3 % of the pot on
  rivers.
- **Closest:** GTO Wizard Single Size [V]; purification and thresholding (2012) [S]; sparse commitment (AAAI 2025) [V].

**I2. Rule extraction with the cost of following the rule.** (M)
- **What:** fit a depth-2 or depth-3 decision tree to a node's strategy over readable features: hand category, draw,
  equity bucket, blocker flags. Print it as 3–6 rules. Lock the player to the rules and report the EV cost.
- **Why:** turns a grid into something a player remembers. The price makes it honest.
- **Test later:** rule cost below 1 % of the pot on most report flops.
- **Closest:** Bertsimas & Paskov 2022 [V]; Ganzfried & Chiswick [V].

**I3. Personal strategy book.** (M)
- **What:** a player-owned file of simplified rules (from I1 and I2) per spot family, each with its price, checked
  automatically against new solves and flagged when a rule's cost grows.
- **Why:** the "solver to practical strategy" conversion players do by hand on 2+2 [S], kept up to date by theta.
- **Test later:** a 20-rule book for single-raised pots at 25bb, priced over 95 flops.
- **Closest:** PokerSkill's expert rule library [V].

**I4. Tree doctor.** (S)
- **What:** after a solve, flag sizes used under 2 %, sizes within 1.5× of each other with near-equal EV, and lines
  with almost no reach. Propose a smaller tree with its memory saving and measured EV change.
- **Why:** tree building is tedious (§2.9), and theta already estimates memory [T].
- **Test later:** the default single-raised-pot preset loses less than 0.1 % of the pot after pruning.
- **Closest:** GTO Wizard Dynamic Sizing [S]; round 1's N3.

**I5. Turn and river aggregate reports.** (M)
- **What:** extend flop reports to every turn (or river) after a fixed flop line, with groups by turn class. The "Turn
  cards" view already classifies turn cards [T].
- **Why:** a standard Pio, GTO+ and Deepsolver study view [V]; requested in postflop-lab #19 and #79 [V].
- **Test later:** K72r, c-bet b33 then call, all 49 turns. Compare wall time with the existing turn-cards view.
- **Closest:** GTO+ turn and river aggregate [V]; Deepsolver runout reports [V].

**I6. Multiway heuristics card.** (M)
- **What:** from exact 3-way river and turn solves, summarise how betting changes with a third player (frequency, size,
  bluff share) against the heads-up solve of the same ranges.
- **Why:** multiway is where players feel lost (§2.3), and theta is one of few tools with exact 3-way [T].
- **Test later:** 10 three-way rivers against their heads-up twins; check whether the deltas are stable.
- **Closest:** GTO Wizard 3-way postflop [V]; multiway courses [R].

**I7. "What changed" diff for any two solves.** (S)
- **What:** a generic diff of two nodes (stack variants, lock vs no lock, ICM vs ChipEV, two sizes): per-hand change,
  the actions that flipped, and the EV shift. I15 is its ICM preset.
- **Test later:** the diff of a 20bb vs 25bb open names the hands that drop out.
- **Closest:** GTO Lab Compare Strats [S]; theta's report Compare [T].

### Training

**I8. Range-painting trainer, graded exactly.** (S–M)
- **What:** show a node. The player paints a range per action (theta's range editor [T]). theta locks it and computes
  the opponent's best response, then reports the EV lost against equilibrium and the costliest cells.
- **Why:** grades construction, not single hands. Uses theta's best response and locks [T].
- **Test later:** paint a BB defence at 20bb and check that the cost ordering matches intuition.
- **Closest:** Jurojin range builder [V]; GTO Wizard drills [V].

**I9. Spaced repetition of your own mistakes.** (S)
- **What:** every graded decision (My hands, Quiz, Play review [T]) becomes a card keyed by spot family. An FSRS-style
  scheduler orders them by forgetting curve × EV at stake.
- **Test later:** schedule 200 past mistakes and check that the daily queue stays under 20.
- **Closest:** GTO Gecko [V]; Settles & Meeder [S]; Latimier et al. [S].

**I10. Study priority by EV at stake.** (S)
- **What:** rank spot families by reach frequency (from VAULT) × EV gap between the best and worst reasonable action ×
  the player's error rate. It is a value-of-information list for "what to study next".
- **Why:** focuses study time where it pays.
- **Test later:** compare the top 10 with a coach's own priority list.
- **Closest:** GTO Wizard Analyzer filters [V].

**I11. Novelty spots.** (S)
- **What:** find nodes where theta's strategy differs most from the player's measured play (or from the population),
  weighted by EV. "Theory does this and you never do."
- **Why:** Go players improved through novel engine moves [S].
- **Test later:** run on VAULT stats against the corresponding preflop solves.
- **Closest:** Shin et al. 2023 [S].

**I12. Puzzle mode.** (S)
- **What:** a drill set of only those nodes where one action is near-pure and the EV gap to the next action is large
  (chess "puzzle rush"), timed.
- **Why:** mixed spots frustrate drilling (§2.1). Puzzles train the decisions that matter, at speed.
- **Test later:** filter a flop report for gaps over 5 % of the pot and count usable puzzles.
- **Closest:** chess puzzle trainers [R]; Postflop+ grades and Elo [V].

### Player models and exploits

**I13. Empirical-Bayes shrinkage for VAULT models.** (S)
- **What:** replace the hard `min_n` cut-off [T] with a beta-binomial (or hierarchical) estimate per spot: player →
  player type → population → equilibrium prior, with a credible interval. Optionally a mixture of player types fitted to
  VAULT.
- **Why:** small cells stop being either dropped or trusted fully. Efron–Morris-style shrinkage is standard in sports
  analytics [R].
- **Test later:** hold out half of each player's hands and compare prediction log-loss against `min_n`.
- **Closest:** HRC LineEV stats [V]; Teófilo & Reis clusters [S].

**I14. Confidence-gated exploits with a loss budget.** (M)
- **What:** an extension of N6 / E16:
  - exploit a read only when its interval excludes equilibrium;
  - cap the worst-case loss (best response) at a budget;
  - widen intervals for showdown censoring.
- **Test later:** add it as an arm of E16.
- **Closest:** Li & Huang 2607.28520 [V]; Guo 2608.09954 [V]; Ganzfried & Sandholm 2015 [S].

**I22 (below) builds pool bots on these models.**

### ICM, final tables, satellites, bounties

**I15. ICM-vs-ChipEV twin with risk premium.** (S)
- **What:** solve the ChipEV twin automatically (warm-started, E11). Show the diff grid, each seat's risk premium
  against each other seat (theta exports bubble factors [T]), and a "covered / covering" label per pair.
- **Test later:** a 9-handed final table with a short stack; check that the risk premium ordering matches course
  material.
- **Closest:** GTO Wizard ICM-vs-cEV comparison [V]; GTO Lab Compare Strats [S].

**I16. Hand history to tournament spot, deep preflop graded.** (M)
- **What:**
  - Parse a tournament hand.
  - Take payouts from a saved structure (or ask once).
  - Estimate the field from players left and the average stack.
  - Solve the full preflop tree at that table under MTT ICM (cached).
  - Grade decisions deeper than `max_push_bb` [T].
- **Test later:** 50 VAULT tournament hands at 20–40bb, graded under ChipEV and ICM.
- **Closest:** GTO Wizard tournament-ID import [V]; GTOpen #216 [V].

**I17. Stack-off threshold cards.** (M)
- **What:** batch postflop solves across depths of 15/20/25/30/40/50bb, single-raised and 3-bet pots, ChipEV vs ICM,
  covered vs covering. Report the weakest hand class that commits, per board class, as one table.
- **Why:** a memorable rule for a costly MTT leak area [R].
- **Test later:** one depth and one role on 47 flops first.
- **Closest:** ICM postflop courses [R]; GTO Wizard ICM postflop [S].

**I18. ICM model sensitivity band.** (S–M)
- **What:** show a decision's EV under Malmuth–Harville, FGS, continuation [T], and DCM or Diaconis–Ethier [V]. Flag
  decisions whose best action flips between models.
- **Why:** shows when the ICM model itself is the uncertainty.
- **Test later:** count the flips over a final-table push/fold grid.
- **Closest:** HRC's choice of equity models [S]; Besalú 2021 [V].

**I19. Deal calculator with better equity models.** (S)
- **What:** an ICM chop, chip chop and "save X, play for the rest" priced by ICM, FGS and continuation, with each
  player's equity per model and the gap.
- **Test later:** 3-handed deals where continuation and ICM differ by more than 1 % of the remaining prize pool.
- **Closest:** GTO Wizard deal detection [V].

**I20. Break-time table packs, solved locally.** (M)
- **What:**
  - Input: one table (seats, stacks, button), players left, average stack and payouts.
  - Output: every seat's open, defence and 3-bet spots for each of the next N buttons, under MTT ICM, saved as one
    browsable pack.
  - Run by the batch runner on the README To do list. Prepared between sessions or on a scheduled break, never fed
    from a live table.
- **Why:** no cloud rate limits. Reuses the solve cache and preflop engine [T].
- **Test later:** time an 8-max 25bb table across 8 buttons on the M3 Pro.
- **Closest:** GTO Wizard preflop ICM from a hand history [V].

**I21. Personal risk preference on top of ICM.** (M, bold)
- **What:** solve with a concave utility over prize money (CRRA, or a bankroll-relative utility) instead of linear $EV.
  Show which decisions change. Finance meets ICM.
- **Why:** a professional with a finite bankroll, or a satellite player, is not risk-neutral. Gilbert's data suggest
  ICM misprices big and short stacks [S].
- **Test later:** a bubble push/fold grid at three risk-aversion levels.
- **Closest:** Gilbert 2009 [S]; Kelly-style bankroll maths [R].

**I22. Pool bots in Play vs theta.** (M–L, bold)
- **What:** Play's opponent plays a VAULT population model (or a preset) through model locks, so you spar against "the
  ACR 20bb pool" and see your win rate against it versus against theory.
- **Why:** practise exploiting, not only defending. Study only, inside theta [T].
- **Test later:** a station bot against the equilibrium bot; the measured exploit gain should match the model's
  best-response EV.
- **Closest:** GTO Wizard player profiles and Play Mode [V/S].

**I23. Three-handed ICM Play mode.** (L, bold)
- **What:** Play vs two theta seats at a 3-handed final table under ICM, using the continuation model for terminal
  values and push/fold at short depths.
- **Why:** final tables decide MTT results. Today Play is heads-up chip EV only [T].
- **Test later:** a push/fold-only version first (≤15bb); compare with Nash ranges.
- **Closest:** none found [R].

**I24. Mystery-bounty pool tracker.** (S)
- **What:** given the bounties already drawn, update the remaining pool's distribution and the expected bounty per
  knockout; feed it to the bounty model.
- **Test later:** compare against GTO Wizard's AI pool estimate on one event [V].
- **Closest:** GTO Wizard mystery bounty solving (Oct 2026) [V].

### Solver and performance (beyond round 1)

**I25. Rare-line refinement switch.** (M)
- **What:** an opt-in perturbed or QRE-style refinement so that lines theta reaches almost never get sensible
  strategies. These matter for Play's off-tree answers and for locks.
- **Test later:** compare LBR on rare lines before and after (E6).
- **Closest:** GTO Wizard QRE claim [S]; Pio 3.12 rare lines [V]; Kubíček et al. 2026 (round 1).

**I26. Interchange: PHH import and export.** (S)
- **What:** read and write the open PHH format beside PokerStars text.
- **Why:** opens the Zenodo corpus and other tools.
- **Test later:** round-trip 1,000 Pluribus hands.
- **Closest:** Kim 2024 [S/V].

### Agents and GUI

**I27. Explain-node operation.** (S)
- **What:** one MCP and API call that returns, for a node:
  - range and nut advantage;
  - per-class strategy;
  - WHY parts;
  - the EV gap to the second action;
  - the I1 simplification cost;
  - a short list of "notable hands".
  It returns facts only, so an agent narrates without computing.
- **Test later:** an LLM's explanations for 20 nodes, checked for factual errors with and without it.
- **Closest:** ToolPoker [V]; DTO and Gecko coaches [V].

**I28. Trust panel.** (S)
- **What:** every result shows exploitability or per-player gain, iterations, and whether the spot is covered by a
  cross-check (HRC fixtures, postflop-solver) [T].
- **Why:** users distrust results they can't check (§2.13).
- **Test later:** a user study is overkill; the check is that every solve page shows the panel.
- **Closest:** Pio's exploitability readout [R].

**I29. Mistake model ("Maia for poker").** (L, bold)
- **What:** train a small model on VAULT decisions to predict what a player of a given profile does in a spot.
- **Uses:**
  - predicts which mistakes a student will make, to seed drills (I9);
  - makes human-like opponents for Play (I22).
- **Test later:** top-1 agreement on held-out VAULT decisions against the population model's frequencies.
- **Closest:** Maia (KDD 2020) [S]; SpinGPT [V].

**I30. Overnight study agent.** (M)
- **What:** an agent recipe, documented rather than built in:
  1. read new hands (My hands);
  2. pick the top spots (I10);
  3. queue solves and reports overnight;
  4. write a lesson page with priced rules (I1, I2) and drill cards (I9) by morning.
- **Test later:** one night, five spots; check the lesson for factual errors.
- **Closest:** none found; theta's MCP makes it possible [T].

### Bold, from other fields

**I31. Final-table endgame tablebases.** (M–L, chess)
- **What:** precompute continuation values (theta's continuation model [T]) for 2–4 players over a stack grid and
  common payout shapes, once. Ship them as a table, so short-handed ICM is a lookup.
- **Test later:** table size and interpolation error against the exact grid for 3 players.
- **Closest:** chess endgame tablebases [R]; ICM Out! (round 1).

**I32. Ensemble forecast of the opponent.** (S–M, weather forecasting)
- **What:** solve against several plausible pool models (nit-ish, station-ish, theory) and show, per hand, the action
  that is best or near-best across the ensemble (a robust choice), plus the spread.
- **Why:** reads are uncertain, and a robust action is easy to remember.
- **Test later:** count hands whose best action is the same in all three models on one node.
- **Closest:** RNR (round 1); robust optimisation [R].

**I33. Win-probability-added for tournaments.** (S, sports analytics)
- **What:** in My hands, express each decision's loss as tournament equity lost (in $ and in % of a buy-in), and sum it
  per tournament: "this tournament's decisions cost X buy-ins".
- **Why:** speaks the MTT player's currency, and makes ICM mistakes visible next to chip mistakes.
- **Test later:** ICM-graded My hands on 10 tournaments.
- **Closest:** sports win-probability-added [R]; GTO Wizard CSTE units [V].

**I34. Exploit Sharpe ratio.** (S, finance)
- **What:** for each exploit (lock or trust level), report the EV gain and the standard deviation it adds, and their
  ratio, so deviations that add variance for little EV are flagged. Under ICM, variance has a price.
- **Test later:** compute it on the trust sweep in `results/gtopen_2026-12-14` [T].
- **Closest:** practitioner variance tests for exploits [R]; Kelly criterion [R].

**Considered and set aside:**
- **Screenshot-to-solve.** GTO Wizard announced it [V]. It edges toward live-table use and adds nothing for study, so
  it stays out [R].
- **A built-in LLM coach.** theta's MCP lets any agent do this; I27 gives the agent facts instead.
- **PLO** (§4.7): real demand, but outside an NLHE MTT player's focus. Revisit if theta goes public.

---

## 6. References

### Practitioners and forums
- Galfond, "Simplify your strategy". https://www.philgalfond.com/articles/simplify-your-strategy/
- PokerNews, Jurojin free range builder (Oct 2025). https://www.pokernews.com/strategy/simplify-gto-strategy-free-bet-range-builder-by-jurojin-49668.htm
- PokerNews, GTO Wizard Player Profiles. https://www.pokernews.com/strategy/gto-wizard-player-profiles-49903.htm
- PokerNews, exploiting non-GTO players with GTO Wizard. https://www.pokernews.com/strategy/how-to-exploit-non-gto-players-with-gto-wizard-49489.htm
- Sklansky, "Go node lock yourself", Card Player (Apr 2024). https://www.cardplayer.com/?p=1103779
- Carter, "The limits of node locking", PokerStrategy. https://www.pokerstrategy.com/news/content/The-limits-of-node-locking_128907/
- Hacker News threads. https://news.ycombinator.com/item?id=41001780 ; https://news.ycombinator.com/item?id=49111523 ; https://news.ycombinator.com/item?id=46569061
- Silver, "ChatGPT is shockingly bad at poker" (May 2025). https://www.natesilver.net/p/chatgpt-is-shockingly-bad-at-poker
- Upswing Level-Up podcast episode. https://podcastaddict.com/upswing-poker-level-up/episode/208634297
- Two Plus Two (all [S]):
  - Solver simplification. https://forumserver.twoplustwo.com/15/poker-theory-amp-gto/solver-simplification-1786492/
  - Improving play with a solver. https://forumserver.twoplustwo.com/15/poker-theory-amp-gto/how-can-i-improve-my-poker-play-using-solver-1796208/
  - Memorising preflop charts. https://forumserver.twoplustwo.com/69/online-no-limit-holdem-cash/what-your-strategy-memorizing-preflop-charts-1809815/
  - Tools for ICM study. https://forumserver.twoplustwo.com/15/poker-theory-amp-gto/good-tools-icm-study-1834925/
  - HRC thread. https://forumserver.twoplustwo.com/167/poker-software/holdemresources-calculator-hrc-1705032/
  - ICMIZER thread. https://forumserver.twoplustwo.com/167/poker-software/icmizer-3-professional-preflop-poker-calculator-advanced-push-fold-quiz-trainer-1206579/
  - Postflopizer thread. https://forumserver.twoplustwo.com/167/poker-software/postflopizer-seamless-powerful-gto-solver-icmizer-team-25-early-bird-prices-1828550/
  - Pio thread. https://forumserver.twoplustwo.com/167/poker-software/piosolver-postflop-equilibrium-solver-holdem-1516187/index103.html
  - Which solver to buy. https://forumserver.twoplustwo.com/69/online-no-limit-holdem-cash/what-solver-should-i-buy-1787077/
  - Running Pio on a Mac. https://forumserver.twoplustwo.com/15/poker-theory-amp-gto/running-piosolver-mac-1836263/
  - Tree building and bet sizes. https://forumserver.twoplustwo.com/15/poker-theory-amp-gto/help-recommended-common-bet-sizes-other-variables-when-building-tree-1813730/
  - Memorize Preflop trainer. https://forumserver.twoplustwo.com/167/poker-software/memorize-preflop-open-source-trainer-memorizing-preflop-poker-ranges-1816772/
  - Multiway ranges. https://forumserver.twoplustwo.com/15/poker-theory-amp-gto/differing-ranges-multiway-pots-1650165/
  - RocketSolver thread. https://forumserver.twoplustwo.com/167/poker-software/rocketsolver-easy-use-next-generation-poker-solver-1820526/
- GTO Wizard feedback board ([S], 403). https://gto-wizard.nolt.io/380 ; https://gto-wizard.nolt.io/742 ; https://gto-wizard.nolt.io/716
- AnkiPokerMaster. https://pypi.org/project/anki-poker-master
- Tournament Poker Edge forum (2015). https://tournamentpokeredge.com/forum/gto-forum/gto-software

### GitHub issues on open solvers
- b-inary/postflop-solver. https://github.com/b-inary/postflop-solver/issues (#12, #14, #28, #38, #46; discussion #18)
- b-inary/desktop-postflop. https://github.com/b-inary/desktop-postflop/issues (#1, #3, #7, #8, #9, #18, #27, #34; discussion #13)
- b-inary/wasm-postflop. https://github.com/b-inary/wasm-postflop/issues
- micamdev/postflop-lab. https://github.com/micamdev/postflop-lab/issues (#12, #19, #20, #79)
- MatthewPDingle/GTOpen. https://github.com/MatthewPDingle/GTOpen/issues (#1, #78, #122, #123, #216)
- google-deepmind/open_spiel (poker issues #243, #1292, #1689). https://github.com/google-deepmind/open_spiel/issues
- felixanderton/poker-mcp. https://github.com/felixanderton/poker-mcp

### Products and changelogs
- GTO Wizard:
  - Patch notes. https://blog.gtowizard.com/category/patch-notes/
  - Custom solutions upgrade (Oct 2026). https://blog.gtowizard.com/custom-solutions-upgrade-and-easier-preflop-icm-setup/
  - PLO upgrades. https://blog.gtowizard.com/plo-upgrades-custom-hu-solving-postflop-icm-nodelocking-more/
  - Simplified solutions. https://blog.gtowizard.com/simplified-solutions-and-a-new-interface/
  - Dynamic Sizing Benchmarks. https://blog.gtowizard.com/dynamic-sizing-benchmarks/
  - Dynamic Sizing 2.0. https://blog.gtowizard.com/introducing_dynamic_sizing_2/
  - Poker subsets and abstractions. https://blog.gtowizard.com/poker-subsets-and-abstractions/
  - Theoretical breakthroughs in ICM. https://blog.gtowizard.com/theoretical-breakthroughs-in-icm/
  - Bounty models explained. https://blog.gtowizard.com/bounty-models-explained-solving-knockout-tournaments/
- PokerNews on GTO Wizard:
  - Preflop ICM (Sep 2026). https://www.pokernews.com/news/2026/09/gto-wizard-now-comes-with-preflop-icm-solving-52401.htm
  - Multiway preflop (Feb 2026). https://www.pokernews.com/news/2026/02/gto-wizard-launches-multiway-preflop-solver-50550.htm
  - 3-way postflop (Aug 2025). https://www.pokernews.com/news/2025/08/gto-wizard-becomes-even-more-powerful-3-way-postflop-spots-49408.htm
  - Aggregated reports (Jun 2025). https://www.pokernews.com/news/2025/06/gto-wizard-customizable-aggregated-reports-48758.htm
  - Plans and pricing (Mar 2026). https://www.pokernews.com/news/2026/03/gto-wizard-subscription-plans-new-features-pricing-50908.htm
  - Analyzer 2.0 (Dec 2024). https://www.pokernews.com/news/2024/12/gto-wizard-unveils-upgraded-hand-history-analyzer-47632.htm
  - GTO Reports and Play Mode (Mar 2025). https://www.pokernews.com/news/2025/03/gto-wizard-game-changing-feature-48276.htm
  - Fair play support (May 2025). https://www.pokernews.com/news/2025/05/gto-wizard-supports-online-poker-operators-48685.htm
  - AI benchmark (Apr 2026). https://www.pokernews.com/news/2026/04/gto-wizard-ai-outperforms-gpt-5-and-grok-4-in-new-benchmark-51020.htm
- pokerfuse, GTO Wizard multiway ICM postflop (Aug 2026). https://pokerfuse.com/latest-news/2026/8/gtowizard-launches-multiway-icm-postflop-solving/
- GTO Wizard Benchmark. https://arxiv.org/abs/2603.23660
- HoldemResources:
  - News. https://www.holdemresources.net/news
  - Pricing. https://www.holdemresources.net/hrc/pricing
- PioSOLVER:
  - Products. https://piosolver.com/products
  - Blog. https://piosolver.com/blog
- Jesolver. https://jeskola.net/jesolver_beta/
- MonkerSolver. https://www.monkerware.com/solver.html
- GTO+:
  - Home. https://www.gtoplus.com/
  - Download. https://www.gtoplus.com/download/
- Simple Poker:
  - Home. https://simplepoker.com/
  - News. https://simplepoker.com/en/News
- GTOBase. https://gtobase.com/
- Deepsolver. https://deepsolver.com/
- ICMIZER:
  - Home. https://www.icmizer.com/
  - ICMIZER 4 beta. https://www.pokerstrategy.com/news/content/try-icmizer-4-for-the-same-price-as-version-3/
  - FGS explained. https://icmizer.com/en/blog/how-fgs-future-game-simulation-calculator-works
- Octopi:
  - pokerfuse (Feb 2026). https://pokerfuse.com/latest-news/2026/2/octopi-poker-different-kind-poker-training-site/
  - PokerNews tool page. https://www.pokernews.com/poker-tools/octopi-poker/
- DTO Poker (App Store). https://apps.apple.com/app/id1458491856
- GTO Gecko (App Store). https://apps.apple.com/us/app/-/id6738748434
- Postflop+ (App Store). https://apps.apple.com/us/app/postflop-gto-poker-trainer/id1488850006
- PLO Mastermind, "The challenges of solving PLO". https://intercom.help/plo-mastermind/en/articles/9894798-the-challenges-of-solving-plo

### Literature
- Ganzfried, Sandholm, Waugh. Strategy purification and thresholding. AAMAS 2012. https://ifaamas.csc.liv.ac.uk/Proceedings/aamas2012/papers/3E_4.pdf
- Afiouni, Černý, Ling, Kroer. Commitment to sparse strategies in two-player games. AAAI 2025. https://arxiv.org/abs/2412.14337
- Hawkin, Holte, Szafron. Automated action abstraction. AAAI 2011. https://ojs.aaai.org/index.php/AAAI/article/view/7880 ; sliding windows, AAAI 2012. https://ojs.aaai.org/index.php/AAAI/article/view/8401
- Kroer, Sandholm. Discretization of continuous action spaces. AAMAS 2015. https://ifaamas.csc.liv.ac.uk/Proceedings/aamas2015/aamas/p47.pdf
- Ganzfried, Sandholm. Action translation: the pseudo-harmonic mapping. IJCAI 2013. https://ijcai.org/proceedings/2013/29
- Li, Fang, Huang. RL-CFR. https://arxiv.org/abs/2403.04344
- Martin, Sandholm. Simultaneous incremental support adjustment and metagame solving. https://arxiv.org/abs/2406.08683
- Bertsimas, Paskov. World-class interpretable poker. Machine Learning 2022. https://dspace.mit.edu/handle/1721.1/142962.2
- Ganzfried, Yusuf. Computing human-understandable strategies. https://arxiv.org/abs/1612.06340
- Ganzfried, Chiswick. Most important fundamental rule of poker strategy. https://arxiv.org/abs/1906.09895
- Schut et al. Concept discovery and transfer in AlphaZero. https://arxiv.org/abs/2310.16410
- Lin et al. How far are LLMs from professional poker players? (ToolPoker). ICLR 2026. https://arxiv.org/abs/2602.00528
- PokerSkill. https://arxiv.org/abs/2605.30094
- Shin, Kim, Lee, Kim. Superhuman AI can improve human decision-making by increasing novelty. PNAS 2023. https://arxiv.org/abs/2303.07462
- McIlroy-Young, Sen, Kleinberg, Anderson. Maia. KDD 2020. https://arxiv.org/abs/2006.01855
- Latimier, Peyre, Ramus. Spacing retrieval practice: a meta-analysis. Educ. Psych. Review 2021. https://doi.org/10.1007/s10648-020-09572-8
- Settles, Meeder. Half-life regression. ACL 2016. https://aclanthology.org/P16-1174/
- Ye, Su, Cao. Stochastic shortest path spaced repetition. KDD 2022. https://doi.org/10.1145/3534678.3539081
- Southey et al. Bayes' Bluff. UAI 2005. https://arxiv.org/abs/1207.1411
- Ganzfried, Sandholm. Safe opponent exploitation. ACM TEAC 2015. (No URL checked.)
- Bard, Johanson, Burch, Bowling. Online implicit agent modelling. AAMAS 2013. https://www.cs.ualberta.ca/~games/poker/publications/AAMAS13-modelling.pdf
- Ganzfried, Sun. Bayesian opponent exploitation in imperfect-information games. https://arxiv.org/abs/1603.03491
- Ganzfried, Wang, Chiswick. Opponent modeling in multiplayer imperfect-information games. https://arxiv.org/abs/2212.06027
- Ganzfried. Consistent opponent modeling. https://arxiv.org/abs/2508.17671
- Liu et al. Safe opponent-exploitation subgame refinement. NeurIPS 2022. https://neurips.cc/virtual/2022/poster/54171
- Ge et al. Safe and robust subgame exploitation. ICML 2024. https://proceedings.mlr.press/v235/ge24b.html
- Li, Huang. Confidence-scheduled restricted responses. https://arxiv.org/abs/2607.28520
- Guo. Safe observation capacity under showdown censoring. https://arxiv.org/abs/2608.09954
- Wang et al. When not to exploit. https://arxiv.org/abs/2612.08993
- Kim. Recording and describing poker hands (PHH). https://arxiv.org/abs/2312.11753 ; dataset: https://zenodo.org/doi/10.5281/zenodo.10796885
- Potter van Loon, van den Assem, van Dolder. Beyond chance? PLOS ONE 2015. https://doi.org/10.1371/journal.pone.0115479
- Teófilo, Reis. Identifying player strategies in NLHE. https://arxiv.org/abs/1301.5943
- van der Kleij. MCTS and opponent modeling through player clustering. MSc thesis 2010. https://www.ai.rug.nl/~mwiering/Tom_van_der_Kleij_Thesis.pdf
- Zhuang et al. PokerBench. AAAI 2025. https://arxiv.org/abs/2501.08328
- Huang et al. PokerGPT. https://arxiv.org/abs/2401.06781
- Maugin, Cazenave. SpinGPT. ACG 2025. https://arxiv.org/abs/2509.22387
- Yi, Yi. Beyond game theory optimal. https://arxiv.org/abs/2509.23747
- Diaconis, Ethier. Gambler's ruin and the ICM. https://arxiv.org/abs/2011.07610
- Besalú. The Dependent Chip Model. https://arxiv.org/abs/2102.07738
- Gilbert. The Independent Chip Model and risk aversion. https://arxiv.org/abs/0911.3100
- Bowling, Burch, Johanson, Tammelin. Heads-up limit hold'em poker is solved. Science 2015. https://doi.org/10.1126/science.1259433
- Waugh. A fast and optimal hand isomorphism algorithm. AAAI workshop 2013. (No URL checked.)
- Ganzfried, Sandholm. Potential-aware imperfect-recall abstraction with EMD. AAAI 2014. https://ojs.aaai.org/index.php/AAAI/article/view/8816
- PokerNews, What is real-time assistance? (2020). https://www.pokernews.com/news/2020/10/what-is-meant-by-real-time-assistance-rta-38054.htm

theta's sources for every [T] claim: `README.md`, `docs/ARCHITECTURE.md`, `docs/USAGE.md` (§6, §13, §14, §18, §19),
`docs/reference/models.md`, `docs/reference/play.md`, `results/gtopen_2026-12-14/README.md`,
`docs/research/methods_2026-12-15.md`.
