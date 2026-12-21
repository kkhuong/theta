# Research experiments: proposal (2026-12-14)

Ideas from recent papers (2025–2026) and from GTOpen, each turned into a test theta can run. These are proposals, not
results. Nothing here changes a default unless the test shows it is correct and measurably better (CLAUDE.md). The
rest become opt-in settings, or are dropped and the reason logged.

## Protocol for every experiment

- **Spot suite** (fixed, in `results/`, ante stated):
  - heads-up turn `turn_srp` and the K72r flop (postflop-solver's benchmark);
  - 3-way `river_srp3` and `turn_srp3` (BB ante 1bb on top, 97.5bb behind);
  - an ICM final-table river and turn (6-max FT, 40/25/15/10/6/4);
  - 3-handed push/fold, 10–20bb, ICM and FGS (ante 0.125bb from every stack);
  - an 8-max 20bb preflop (Octopi comparison, BB ante 1bb).
- **Measures:**
  - exploitability (heads-up) or each player's best-response gain (3-way, ICM) against iterations and wall time;
  - memory;
  - for strategy changes, the EV difference evaluated in the exact game.
- **Rules:**
  - median of 3 runs;
  - the machine is otherwise idle (`pgrep -fl "theta tune"` empty, swap flat);
  - before and after logged in `results/<name>_<date>.md`.

## Proposed experiments

| # | Experiment | Source | Question | Success means | Cost | Priority |
|---|---|---|---|---|---|---|
| E1 | **Tournament continuation values instead of ICM** | "ICM Out!" (Li & Huang, arXiv 2608.09586, Aug 2026) | Valuing stack outcomes by solving the rest of a small tournament (2–4 players left) instead of the ICM formula: how much do jam/call ranges and $EV change, and how does it compare with theta's FGS? | Reproduce their 3-player result (ICM error $9,036 on $1M, jam frequency ±14%). Then on theta's FT spots, the new model gains $EV over ICM and FGS when evaluated in the full tournament model. If so: a new payoff model `continuation` for short-handed endgames. | 1–2 days | **High** (MTT play) |
| E2 | **Update-rule variants** | SAPCFR+/APCFR+ (arXiv 2503.12770); scale-invariant IREG-PRM+ (Zhang, Anagnostides & Sandholm, 2510.04407); asymmetric step sizes applied to DCFR | Do any reach 0.3% of the pot faster than DCFR on the spot suite (heads-up, 3-way, ICM)? | ≥10% less time to the target on most spots with the same memory: a new default if on all, else an opt-in variant (`cfr_variant`). | ~1 day | **High** (cheap) |
| E3 | **Half-memory solving (last iterate)** | Last-iterate convergence of scale-invariant RM (arXiv 2611.36410, Nov 2026) | Can theta solve with the current strategy only (no average-strategy array) and still converge on real trees? | Reaches 0.3% of the pot within 1.5× the time using ~50% of the memory: an opt-in "low memory" mode, so bigger trees (3-way flops) fit in 18 GB. | 1–2 days | Medium–high |
| E4 | **Better convergence for non-zero-sum spots** (ICM, FGS, bounties) | Sychrovský, MacQueen, Wright, …, Bowling, "Approximating Nash Equilibria in General-Sum Games via Meta-Learning" (Alberta, arXiv 2504.18868); "Meta-Learning in Self-Play Regret Minimization" (2504.18917) | Where do theta's per-player gains plateau on ICM postflop and FGS preflop with DCFR, CFR+ and PCFR+? Does a meta-learned or adjusted regret minimizer lower the plateau? | Lower plateau gains (closer to Nash) at similar time: an opt-in variant for payoff models other than chip EV. Step 1 (measuring the plateau) is useful on its own: it documents how reliable ICM postflop answers are. | 1 day to measure; 3–5 days if meta-learning is built | Medium |
| E5 | **Compiled CFR loop** | GPU-CFR (arXiv 2609.11923): compile the tree once to flat arrays and replay the same pass | Faster iterations for theta's multiway and enumerated preflop trees on the CPU and the Metal GPU? (The heads-up kernel is already flat.) | ≥1.3× faster per iteration with identical results. | 2–3 days | Low–medium |
| E6 | **Bot strength for Play vs theta** | Local Best Response (Lisý & Bowling, Alberta, 2017); Kubicek, Lisy & Sandholm gadget refinements (2601.17131) | How exploitable is theta's real-time play in full heads-up hands? Does the resolving gadget with refinement beat max-margin and unsafe re-solving? | A measured LBR (in mbb per hand) for each re-solving method, and the best one as Play's default. | Part of the Play job; LBR ~1 day | Medium (in progress) |
| E7 | **Stochastic rounding in 16-bit storage** | GTOpen | Does reproducible stochastic rounding of 16-bit regrets speed convergence? | Faster to the target with the same bits: the default for 16-bit. | Part of the GTOpen job | (in progress) |
| E8 | **Learned flop values in preflop solves** | GTOpen's leaf net; DeepStack/ReBeL value nets | Does a small net trained on theta's own flop solves bring 8-max 20bb closer to Octopi than the bucket model (gap 1.43 points per action)? | Smaller gap: opt-in `postflop: leafnet` (default only if better everywhere). | Part of the GTOpen job (overnight data) | (in progress) |
| E9 | **Safe 3-way re-solving check** | Li & Huang, "Safe Subgame Resolving in Multiplayer Games" (arXiv 2611.25981, code on GitHub) | Only if theta ever re-solves 3-way spots during play | — | — | Deferred |

Not proposed:
- neural CFR (Deep PDCFR+), embedding-based abstraction and LLM agents: they replace exact solving;
- RocketSolver/Monker-style multiway abstraction: on hold (decided 2026-12-14).

**Results of E1-E5** (stream W25, 2026-12-14): `results/experiments_2026-12-14.md`. E2: no new default, the variants
are opt-in `cfr_variant` values; E3: opt-in `low_memory`; E1: reproduced, opt-in `equity.model` `continuation`;
E4: no large plateau (step 2 not built); E5: dropped (leaf evaluation dominates).

## Suggested order and budget

1. **E2 and E3 together** (same harness, 2–3 days of agent time, one experiment at a time on an idle machine).
2. **E1** (1–2 days): the most useful for tournament play.
3. **E4 step 1** (measure the plateau); build only if the plateau is large.
4. **E5** if E2/E3 leave the iteration cost as the bottleneck.

E6–E8 are already part of the running Play and GTOpen jobs.
