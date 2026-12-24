# Speed and accuracy techniques of commercial and open poker solvers (research notes, 2026-12-21)

Scope: PioSOLVER, GTO Wizard (incl. GTO Wizard AI / Ruse tech), GTO+, Simple Postflop, MonkerSolver, HRC,
postflop-solver (desktop/wasm), GTOpen, and 2025–2026 newcomers (TexasSolver GPU, ART/GTO, LeakPrice). Labels used
throughout: **[vendor]** = claim by the tool's maker; **[indep]** = measured by a third party; **[local]** = read from
the vendored source/docs in this repo. No GTO Lab automation was used or described. Theta context (from
`theta/docs/guide/theta_solver.tex`, table `tab:t-field`): DCFR (1.5,0,2) default; 16-bit w/ stochastic rounding; 8-bit
river regrets; Metal + CubeCL GPU; Theta beat postflop-solver on its K72r benchmark (112.6 s vs 163.9 s to 0.3 % pot,
11 threads). The guide already states "there is no independent head-to-head benchmark of these solvers" — this
research confirms that is still true as of Dec 2026.

## 1. Algorithms, schedules, storage, isomorphism, memory, parallelism, precision

### Takeaway
The open engines (postflop-solver, GTOpen) converge on the same recipe Theta uses — vectorised DCFR, suit
isomorphism, 16-bit quantised regrets with per-node scale, SIMD/rayon or CUDA — and PioSOLVER's only public algorithm
news is a new "V4" (3.10, Jul 2026) with a RAM-vs-CPU trade-off knob; GTO Wizard's speed comes from not solving future
streets at all (neural value estimates + street-by-street solving), not from a faster CFR.

### Cited Findings
**postflop-solver (b-inary; suspended Oct 2023) [local + vendor]**
- DCFR with γ = 3.0 instead of the paper's 2.0, and the cumulative strategy is **reset whenever the iteration count is a power of 4**; f32 everywhere with f64 temporaries for summations; optional compression = 16-bit integers per node with one f32 scale factor; isomorphic turn/river deals merged (monotone flop → skip 2 of 3 suits); hand-tuned unsafe Rust with assembly review for SIMD; rayon multithreading; only open solver (at the time) with exact bunching (up to 4 folded players), which "slows down the computation significantly"; optional custom allocator to cut allocator calls — `theta/vendor/postflop-solver/README.md` (repo snapshot; dev suspended Oct 2023), mirrored at [GitHub b-inary/postflop-solver](https://github.com/b-inary/postflop-solver).
- Author stopped open development in Oct 2023 "to develop a poker solver as a business" — [README / issue #46](https://github.com/b-inary/postflop-solver/issues/46). Which commercial product that became is not stated in what I read (gap).
- Exploitability is computed in chips by the library; GUIs show it as % of the **starting pot**; author "thinks" Pio and GTO+ do the same — [postflop-solver discussion #43](https://www.github.com/b-inary/postflop-solver/discussions/43) (opinion, not Pio documentation).

**GTOpen (MatthewPDingle; Apache-2.0; active Dec 2026) [local]**
- DCFR (α=1.5, β=0, γ=2), alternating updates, vectorised over hands; CFR+ and PCFR+ selectable; default storage **i16 regrets + u16 strategy sums quantised per node against the node's max magnitude** ("faster on big trees because CFR is memory-bandwidth bound"); CPU updates use **reproducible stochastic rounding**, one shared threshold per block so hand permutations/equal values round consistently, extrema exact; saves stay f32; zero-allocation traversal; rayon across chance branches with disjoint unsafe slices — `theta/vendor/GTOpen/docs/technical_reference.md` (Engine section).
- Bug class worth knowing: skipping branches where the **opponent reach is zero** also skipped the traverser's own average-strategy updates and regret discounts → stale averages; plus nearest rounding in 16-bit silently dropped sub-step updates. On a deep-SPR AdAc9h all-in tree, compressed DCFR stalled at 3.54 % pot (it. 200); with both fixes 0.683 % at it. 200 and target 0.5 % at it. 240 — `theta/vendor/GTOpen/docs/postflop_convergence.md` (GitHub issue #1).
- CUDA postflop: showdown boundaries per river hand precomputed (removes binary searches per terminal per iteration), exploitability on GPU with reusable evaluation graphs and batched root downloads, packed visited action arenas, scratch reuse across tree levels; deterministic f32 sums replaced unordered atomics in the fold kernel — `docs/postflop_performance.md` (2026-09-07) and `research/autoresearch/gpu-pass.md` (GPU pass 2, 2026-09-07).
- GPU pass 2 (3-hour automated research pass, 18 hypothesis families, 14 kept): preflop 6/8/9-seat iterations −34 %/−40 %/−41 %; postflop rainbow/two-tone iteration −11.5 %/−9.3 %, time-to-0.3 % −8.0 %/−7.6 %. Kept: specialisation for common action counts, CUDA graphs, adaptive 256/64-thread launches, exact 128-thread reach-mass reduction, removing the preflop sigma arena. **Rejected**: universal shared terminal uniforms, card-run loops, explicit equity-loop unrolling, parallel upload decoding — `theta/vendor/GTOpen/research/autoresearch/gpu-pass.md`.
- GTOpen's GPU kernels solve the **full** tree; Theta's GTOpen port notes say Theta's GPU kernels also expand a reduced (isomorphic) tree to full, so iso savings (1.57× paired, 3.10× trips on CPU) are CPU-only today — `theta/results/gtopen_port_2026-12-20/README.md`.
- Preflop flop leaves priced by a net trained on exact flop solves (v2): leaf totals within 0.2–0.7 % pot of exact flop solves on 6 held-out games; per-class leaf values off 0.5 % pot vs 6.4 % for the heuristic `balanced` model; retraining noise moves class frequencies 0.8 pts avg, >10 pts on some borderline hands; nets' totals 0.1–1.8 % pot too high (nothing ties outputs to the pot-minus-rake constraint) — `technical_reference.md` §learned leaves (2026-11). Directly relevant to Theta's leaf nets.
- ICM postflop exact in 3-way via a 3×3 per-terminal table plus order corrections, computed with inclusion–exclusion over the four cards — `technical_reference.md` §ICM.

**PioSOLVER [vendor]**
- 3.10 (2026-07-01): new default algorithm **"V4"** replaces `pio_cfr`; "not a simple speed improvement", converges to very high accuracy on more tree types; average **1.5–2× faster**, gain grows with tree size/complexity and with tighter accuracy targets. Two variants: `v4_small` (default, more CPU work) and `v4_large` (**2× memory, less CPU work**); Pio prompts you to benchmark which is faster per machine; notes that 16+ core machines with dual-channel RAM are RAM-bandwidth-bound. Saves 12–17× smaller (full), 10–15× (no rivers), 4–7× (no turns) — [PioSOLVER 3.10 blog, 2026-07-01](https://piosolver.com/blog/2026-07-01-new-alg/).
- Benchmark page: AMD EPYC 7520P 32-core, 8×32 GB DDR4, Pio 3.10.0; four targets 0.5 % → 0.05 % pot; speedup = geometric mean over targets both reached (0.05 % excluded); actual numbers render client-side and were not retrievable — [piofiles.com/benchmark/v4](https://piofiles.com/benchmark/v4).
- 3.0 (2023-10-02): "Fast Loads" read saves from disk lazily; multiway/PLO researched but "nowhere near" release quality — [PioSOLVER 3.0 blog](https://piosolver.com/blog/2023-10-02-piosolver-3.0/).
- Pro uses up to 16 threads; Edge (preflop solver) wants ≥64 GB RAM, supports 64 cores, and ships per-CPU-architecture compiles worth "5–10 %" over Pro — [Pio product comparison](https://piosolver.com/docs/product_comparison/) (undated, ©2026).

**GTO Wizard AI (Ruse-derived) [vendor]**
- Engine built by Ruse AI (acquired). Combines traditional solving with neural nets that **predict future-street EV**; AI solutions "don't compute future-street strategies"; rivers are solved exactly without nets and re-solved in real time to 0.1 % Nash distance — [GTO Wizard AI Benchmarks, 2023-07-19, updated Apr 2025](https://blog.gtowizard.com/gto-wizard-ai-benchmarks/).
- 3-way (2025-08-05): solves **one street at a time** — 259 flop nodes instead of 7.5 M for the whole tree; per-iteration 3-way costs ~1.5× HU on flop/turn, 2× on river; supports side pots, any rake, bunching; targets a **QRE "very close to Nash"** because multiway NE lacks 2p0s guarantees — [GTO Wizard AI 3-way Benchmarks](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/).
- Apr 2025: custom AI solves switched to **Quantal Response Equilibrium** (mistake probability proportional to that mistake's regret); pre-solved library stays NE — [r/Poker_Theory repost of GTO Wizard announcement](https://redlib.cypherpunktools.com/r/Poker_Theory/comments/1k0qurm/quantal_response_equilibrium_the_next_evolution) (secondary copy; original post 2025-04-16 per [QuintAce page](https://quintace-internals.pages.dev/media-partners/cfr-drl-gto-based-learning/), a competitor source).
- Dynamic Sizing: start with all candidate sizes, repeatedly **remove the size that adds least value** (an ML model on frequency, EV and "removal regret" predicts which), re-solve with the AI, repeat; auto mode picks the number of sizes from SPR. River: 1 dynamic size loses ~0.05 % (OOP) / 0.04 % (IP) pot vs the best single size and ~0.30 % vs an 8-size tree — [Dynamic Sizing: A GTO Breakthrough, 2023-08-21](https://blog.gtowizard.com/dynamic-sizing-a-gto-breakthrough/).
- 2026 product additions (titles only, no technical detail retrieved): custom multiway preflop solver ([PokerNews, Feb 2026](https://www.pokernews.com/news/2026/02/gto-wizard-launches-multiway-preflop-solver-50550.htm)), PLO solver updates ([PokerNews, Jul 2026](https://www.pokernews.com/news/2026/07/gto-wizard-launches-major-updates-to-its-plo-solver-52006.htm)), preflop ICM solving ([PokerNews, Sep 2026](https://www.pokernews.com/news/2026/09/gto-wizard-now-comes-with-preflop-icm-solving-52401.htm)).

**HRC [secondary/forum]**
- Classic edition uses postflop abstraction with 256 buckets, Pro up to 16k buckets; Pro had a beta postflop solver; Classic solves up to 50,000 nodes, Pro "unlimited up to RAM" — [PokerStrategy HRC support thread](https://www.pokerstrategy.com/forum/poker-tools-1361/official-support-thread-holdemresources-calculator-213128/paged/9/) and [PokerStrategy HRC page](https://www.pokerstrategy.com/poker-software-tools/holdem-resources-calculator/) (undated forum posts; current status unclear).
- Monte Carlo engine for postflop equity realisation; "equity calculations always at full accuracy, speed setting affects only initial ranges" — same support thread (undated).

**MonkerSolver [secondary]**
- Builds a full 6-max preflop+postflop tree in ~2 min, then tunes abstraction buckets to fit RAM — [VIP-Grinders MonkerSolver review](https://www.vip-grinders.com/poker-tools/monkersolver-review/) (affiliate review); "existing solvers use abstraction… MonkerSolver is good at multiway abstraction" — [postflop-solver issue #23](https://www.github.com/b-inary/postflop-solver/issues/23).

**GTO+ [secondary]**
- Reviewer: GTO+ targets the same accuracy standard as Pio (figure garbled, likely 0.25 %), and saves are compact (10–35 MB) — [VIP-Grinders GTO+ review](https://www.vip-grinders.com/?p=144505). No official changelog found.

### Inferences
- Theta's storage recipe (16-bit + stochastic rounding) is now industry-standard in open code; Theta's 8-bit river regrets remain the only known in-solve 8-bit scheme. The GTOpen "zero opponent reach skips own averages" bug is a cheap audit item for Theta's `low_memory`/`compact` paths and any GPU path that prunes zero-reach subtrees (gain: correctness; cost: hours; risk: none).
- Pio V4's small/large split is a RAM-bandwidth vs recompute trade-off with a per-machine auto-benchmark — Theta already auto-tunes answer-neutral settings; a "store vs recompute" axis (e.g. cache terminal/showdown intermediates vs recompute; store CFVs per node vs recompute) is a candidate knob for the M3 Pro's 150 GB/s bandwidth. Expected gain unknown (Pio claims part of 1.5–2×); accuracy risk none if answer-neutral.
- postflop-solver's power-of-4 strategy-sum reset is a known cheap trick to drop early bad iterates; Theta has it as `dcfr-pf`. Not new.
- **Iso on GPU** is a real gap: both GTOpen and Theta expand iso-reduced trees on GPU. Paired/trips/monotone flops would get 1.5–3× less GPU work and memory. Cost: medium (chance-node mapping in kernels); risk: low with differential tests.
- GTO Wizard's speed (1–5 s flops) is architectural: street-by-street solving with neural continuation values. That is the same class of technique as Theta's preflop leaf nets, applied postflop. GTOpen's measured leaf-net error (0.2–0.7 % pot totals; class values 0.5 % pot) gives a public reference bar for Theta's leaf nets, and GTOpen's "totals not constrained to pot-minus-rake" finding suggests adding a sum constraint/projection layer to Theta's net outputs (gain: removes systematic 0.1–1.8 % pot bias; cost: small; risk: low).
- Dynamic Sizing's greedy "remove least-valuable size, re-solve" is implementable on top of Theta's existing warm-start size search; GTO Wizard's numbers (≤0.05 % pot loss vs best single size on rivers) give a target.

### Gaps
- Pio V4's actual algorithm (no public description); Pio's precision/compression internals; how Pio defines its displayed accuracy (sum vs average of the two players) — no official doc found.
- GTO+, Simple Postflop: no official technical docs or changelogs retrieved; Simple Postflop not covered by any source found.
- MonkerSolver bucket counts/algorithm, HRC's current postflop solver internals: only undated forum/affiliate material.
- Which product b-inary's commercial solver became: not found.
- GTO Wizard's network architecture, training data, and how it handles turn/flop value estimation (ReBeL-style PBS values vs DeepStack-style CFV nets): not public in what I read.

## 2. Published benchmarks and convergence reporting

### Takeaway
All timed benchmarks are run by a vendor or the author of one of the tools; the best "near-independent" data is still
b-inary's 2022-era wasm-postflop table and ART/GTO's Dec-2026 GPU table (run by ART/GTO, but with downloadable configs).
Accuracy units differ (sum vs average of both players' exploitability, % of starting pot), so cross-tool numbers need
normalising.

### Cited Findings
- **wasm-postflop table [author-run, ~2022–23]**: Ryzen 7 3700X, Pio "3betpotFAST" preset with all-in threshold 100 %. 6 threads, to 0.3 % / 0.1 %: Desktop Postflop 16-bit 24.7 s / 44.0 s; Pio "Pio CFR" 28.2 / 60.1 s; Pio original alg. 42.4 / 108.4 s; GTO+ 31.4 / 67.7 s; TexasSolver 149.0 / 285.9 s. 16 threads (Pio Free capped at 6, omitted): Desktop 16-bit 15.1 / 27.0 s; GTO+ 19.7 / 41.7 s. Memory: Desktop f32 1.27 GB, 16-bit 679 MB, GTO+ 705 MB, TexasSolver 2.84 GB. At 0.1 %, Pio/GTO+/WASM agree on bet % (55.19–55.2 %) and EV (105.1); TexasSolver bet 63 % ("presumably incorrect") — [wasm-postflop README](https://github.com/b-inary/wasm-postflop).
- **ART/GTO GPU table [vendor-run, Dec 2026]**: RTX 4070 SUPER 12 GB + Ryzen 7 5700X; 8 spots at 100 bb; target **0.05 % pot averaged per player (= 0.1 % summed)**. ART/GTO 0.9.74: 4-bet pots ~0.6 s, 3-bet pots 6.9–8.4 s, SRPs 20.5–50.3 s; TexasSolver GPU 0.3.0: 2.2–2.7 / 30.6–46.2 / 119–223 s; LeakPrice 2026.12.01.1 similar to TexasSolver GPU; GTOpen 1.18.0: 2.7–3.1 / 55.5–72.1 s and **SRPs did not fit in 12 GB**. Medians: ART/GTO 4.9× TexasSolver GPU, 5.5× LeakPrice, 6.6× GTOpen. ART/GTO 16-bit VRAM ≈2.5 GB SRP, 0.9 GB 3BP; per-iteration 3.7 ms SRP on RTX 5080, 5.7 ms on 4070 SUPER. ART/GTO read each competitor's tree back node-for-node (GTOpen tree rebuilt, not identical). No algorithm disclosed beyond "16-bit default" — [ART/GTO benchmarks](https://artgto.com/benchmarks/).
- **GTOpen [author-run, 2026-09-07]**: RTX 3090; 1,346,813-node flop trees; 51.8 / 31.4 ms per iteration (rainbow / two-tone), 0.3 % pot in 11.1 / 6.7 s; ~5.9 / 3.6 GB GPU memory in compressed mode — `vendor/GTOpen/docs/postflop_performance.md`, [GTOpen GitHub](https://github.com/MatthewPDingle/GTOpen).
- **TexasSolver GPU [developer claim, 2026]**: "~4× faster than Pio" on a QJ2 flop, 24.4 s vs 86.1 s; CUDA on Windows — [CardsChat thread](https://www.cardschat.com/forum/poker-software-tools-61/free-new-gpu-accelerated-gto-solver-561118/) (the 2+2 thread returned 403).
- **GTO Wizard vs Pio [vendor]**: Pio 4,862 s to 0.23 % on 100 bb HU SRP A♠7♥3♦, 95 GB tree, 16 cores @ 5 GHz/128 GB; GTO Wizard AI 1 s to 0.11 % on 2 cores/8 GB — [GTO Wizard AI Benchmarks](https://blog.gtowizard.com/gto-wizard-ai-benchmarks/). Apples-to-oranges: Pio solves the whole tree, GTOW AI solves the flop with neural continuation values; the 95 GB tree size implies a very wide bet menu.
- **GTO Wizard accuracy reporting [vendor]**: "Nash Distance" = max EV loss vs best response / pot. Validation over 900 spots: lock GTOW AI flop strategy for one player in a traditional solver, (a) "loss vs fixed GTO" and (b) re-solve to max-exploit = "loss vs best counter-strategy" (= Nash distance). Engine history of mean flop exploitability: 0.21 % (May 2023–Nov 2024; SRP 0.24, 3BP 0.26, 4BP 0.20; 100 bb 0.23, 20 bb 0.18) → 0.165 % (Nov 2024–Apr 2025) → 0.12 % (Apr 2025 QRE engine, most 0.06–0.18 %). Pre-solved library < 0.30 %, 3BP/4BP often ~0.1 % — [same post](https://blog.gtowizard.com/gto-wizard-ai-benchmarks/).
- **GTO Wizard 3-way [vendor]**: rivers (exact) < 0.1 % pot in ~2 s avg, worst ~4 s (100 spots, SPR 1–20); turns via AI: 175 spots, mean EV loss 0.20 % pot, median 0.19 %, worst 0.44 % (measured per player by locking that player's turn strategy and letting others best-respond, averaged); flop not benchmarked; HU vs 3-way solve times flop 1.9 vs 5.1 s, turn 1.9 vs 3.4 s, river 0.8 vs 2.5 s; traditional solver needs "multiple minutes" on 64 cores for 3-way turns to 0.1 % — [GTO Wizard AI 3-way Benchmarks, 2025-08-05](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/).
- **Competitive validation [vendor]**: GTO Wizard AI beat Slumbot 19.4 ± 4.1 bb/100 over 150k hands (7 s/decision); a 6-size strategy won only 13.1 ± 4.3 — [Dynamic Sizing post](https://blog.gtowizard.com/dynamic-sizing-a-gto-breakthrough/), [Crushing a Top HUNL Poker Bot](https://blog.gtowizard.com/crushing-a-top-hunl-poker-bot/).
- **Default targets**: GTOpen 0.3 % pot default — `vendor/GTOpen/README.md`; TexasSolver config example `set_accuracy 0.5` — [TexasSolver GitHub](https://github.com/bupticybee/TexasSolver); Pio benchmark targets 0.5 → 0.05 % — [piofiles](https://piofiles.com/benchmark/v4).

### Inferences
- The fastest public desktop numbers in Dec 2026 are GPU-based (ART/GTO ≈ 20–50 s to 0.05 % avg on full SRP flops on a 4070 SUPER, ≈2.5 GB VRAM in 16-bit). Theta's Metal path on an M3 Pro (14-core GPU, ~1/3 the FP32 throughput and ~1/3 the bandwidth of a 4070 SUPER) would need roughly parity per-FLOP efficiency to land within 3× of that. ART/GTO's downloadable setup pack makes it the best external target: running Theta on its 8 spots and normalising to "0.05 % average" would give the first public cross-vendor comparison Theta could cite (gain: credibility; cost: a day; risk: none).
- Normalisation matters: ART/GTO's 0.05 % "average" = 0.1 % "sum"; Theta should state which convention its % pot uses next to every comparison.
- ART/GTO's 2.5 GB VRAM for a full SRP flop in 16-bit vs GTOpen not fitting in 12 GB suggests ART/GTO does not keep a fully expanded tree on the GPU (likely iso reduction and/or compact layouts) — inference, not stated.
- GTO Wizard's "lock one side, re-solve to best response" is the same protocol Theta can use to validate its leaf-net-driven preflop solves against exact solves; GTOW's 0.12–0.21 % pot flop numbers set the bar users already accept.

### Gaps
- No independent (non-vendor) timed benchmark covering Pio V4, GTO+, ART/GTO, TexasSolver GPU on identical hardware was found; 2+2 thread was inaccessible (403).
- Pio V4 benchmark figures (page renders client-side).
- Simple Postflop, MonkerSolver, HRC: no timed benchmarks found.

## 3. GTO Wizard AI: neural/depth-limited approach, validation, dynamic sizing

### Takeaway
Publicly, GTO Wizard says only that it solves street by street with neural nets estimating future-street values,
solves rivers exactly, targets QRE (since Apr 2025), and validates by node-locking its flop strategy into a
traditional full-tree solver; the network design is not public.

### Cited Findings
- Neural nets + "lookahead functions" predict future-street EV; future-street strategies are not computed; rivers solved exactly — [GTO Wizard AI Benchmarks](https://blog.gtowizard.com/gto-wizard-ai-benchmarks/).
- Street-at-a-time solving (259 flop nodes vs 7.5 M full tree); multiway targets QRE — [3-way benchmarks](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/).
- Dynamic sizing = greedy backward elimination of sizes guided by an ML model on (frequency, EV, removal regret) plus AI re-solves — [Dynamic Sizing](https://blog.gtowizard.com/dynamic-sizing-a-gto-breakthrough/).
- Validation protocol and accuracy history as in §2 — [GTO Wizard AI Benchmarks](https://blog.gtowizard.com/gto-wizard-ai-benchmarks/).
- A third-party write-up summarises flop Nash distance as 0.12 % and notes others cite 0.21 % (the discrepancy is the engine-version history above) — [jimmc414/poker_solver docs](https://github.com/jimmc414/poker_solver/blob/main/docs/06_gto_wizard_ai.md).

### Inferences
- The depth-limited design (DeepStack/ReBeL family; cf. [Depth-Limited Solving, Brown et al. 2018](https://arxiv.org/pdf/1805.08195)) is what buys seconds-level flops and 3-way. For Theta, the transferable pieces are (a) QRE/entropy-regularised targets for multiway, where NE is not unique, and (b) the locking-based validation harness. Training a postflop value net is a large project (data: many exact turn solves; risk: 0.1–0.3 % pot error floor per GTOW's own figures).
- QRE also stabilises last-iterate behaviour (regularised games converge in last iterate), which may interact well with Theta's `low_memory` last-iterate mode — inference, not a GTOW claim.

### Gaps
- Network architecture, inputs (ranges as 1,326-vectors vs buckets), training set size, and turn-level error on HU spots are not published.

## 4. Node locking, re-solving, multiway, ICM/FGS

### Takeaway
Node locking is standard everywhere; the public detail is in GTOpen (lock spread modes, trust dial/RNR with
average-strategy restart) and GTO Wizard (lock-based validation). Multiway postflop is now shipped by GTO Wizard
(neural, QRE) and GTOpen (beta, exact, GPU); ICM postflop is exact in GTOpen including 3-way; HRC/Pio Edge remain the
preflop references.

### Cited Findings
- GTOpen: range-level locks spread "evenly, least EV loss, or least exploitable"; Exploit = instant best response; re-solve = equilibrium of locked game; changing the trust level **restarts the average strategy** because DCFR's t² weighting otherwise keeps iterates of the old game and warm-started sweeps stall — `vendor/GTOpen/README.md`, `docs/technical_reference.md`.
- GTOpen 3-way: 7-seat coupled-deck preflop game, 1.0 M nodes, 13.1 GB VRAM on RTX 3090, 4.68 s/iteration; preflop 6/8/9 seats 13.0 / 41.8 / 185 ms/iteration after GPU pass 2 — `docs/technical_reference.md`, `research/autoresearch/gpu-pass.md`.
- GTOpen ICM: Malmuth–Harville by DP over placed players with interchangeable equal-stack field players (1,000-player bubble in ms); flop-leaf stack-off parameter k = 0.4 tuned against reference charts — `docs/technical_reference.md` §ICM.
- GTO Wizard 3-way supports side pots, rake and bunching; ICM/preflop were "in development" in Aug 2025 — [3-way benchmarks](https://blog.gtowizard.com/gto_wizard_ai_3_way_benchmarks/); preflop ICM shipped by Sep 2026 — [PokerNews](https://www.pokernews.com/news/2026/09/gto-wizard-now-comes-with-preflop-icm-solving-52401.htm).
- Pio Edge preflop solver needs ≥64 GB RAM, 64-core support — [Pio product comparison](https://piosolver.com/docs/product_comparison/).

### Inferences
- The "restart averages on game change" rule applies to any Theta warm-started re-solve after a lock edit (gain: avoids stalls; cost: trivial; risk: none) — check whether Theta's lock re-solve already does this.
- Lock spread mode "least exploitable" is a feature gap worth checking against Theta's lock UI.

### Gaps
- Pio's node-lock re-solve performance and ICM implementation details: not public beyond "ICM payoffs through commands" (already in Theta's guide).
- MonkerSolver multiway accuracy/timings: none found.
