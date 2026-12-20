# Numbers used in theta.tex and their sources

Paths are relative to `theta/`. "exp" = `results/experiments_2026-12-14.md`.

## Abstract and introduction
- 113 s vs 164 s (K72r to 0.3 % pot), back to back, idle machine (2026-12-15 update): `results/pf_vs_psolver_2026-12-15/README.md` and `check_k72r_quiet.txt` (112.6 s / 163.9 s, 230 / 270 iterations, 0.286 / 0.277 %, OOP 26.083 / 26.089 %, value diff 0.006 %, per-hand 0.183 / 0.323 %). Earlier loaded pair 224.2 s / 328.2 s: `results/engine_2026-12-14.md`.
- O(52n) chip EV, O(100n) ICM three-way evaluators: `crates/theta-multiway/README.md` ("Showdown with three-way card removal").
- 1.45-3x fewer deals with runouts: `results/mc_cache_2026-12-14.md` (3x push/fold; 1.9x / 1.45x 8-max).
- 2.4-7.3 % → 0.04-0.11 % of pot (safe re-solving): `results/play_2026-12-14.md`, `results/play_2026-12-14/safe_resolving.txt`.
- six CFR variants (sapcfr+, apcfr+, apdcfr+, sapdcfr+, iro-prm+, ireg-prm+): exp, E2.
- GPU 4.7-8.3x with exact bunching: `results/finish_2026-12-14.md` §1.

## System overview (§3)
- "1,100 tests": full suite on main after refactor phase 1 (76871b5, 2026-12-16): 1,100 passed, 0 failed, 14 skipped under cargo-nextest; `results/refactor_phase1_2026-12-16/README.md`. Earlier "more than 1,000": 1,073 on main 22e399b (`results/layout_2026-12-15/README.md`).
- Estimate accuracy: heads-up memory ~2 %: `results/engine_2026-12-14.md` (estimate paragraph); multiway CPU ±30 %: `crates/theta-multiway/README.md` ("Estimate before solving").
- Memory limit default half of free memory: `README.md` ("Speed and memory").
- `.theta` sizes 280.7 / 119.4 / 39.1 MB, 149,929 nodes; round trip exact: `docs/reference/solver.md` ("theta's save format").
- 818,805 triples, 13 outcomes: `docs/reference/solver.md` ("Data files").
- HRC agreement 2-9 players, zero difference; java Math exp/ln/pow: `docs/reference/solver.md` ("How it is checked", "Monte Carlo engine").
- Machine (M3 Pro 5P+6E, 14-core GPU, 18 GB): `CLAUDE.md`, `results/tune_2026-12-14.md`.
- Load averages 7-100: `results/play_2026-12-14.md` (7-19, 10-40), `results/multiway_2026-12-14.md` (20-100).
- Medians of 3 rotated repeats after warm-up: exp (header).

## §4.1 Heads-up kernel
- DCFR alpha 1.5, negative x 0.5, gamma 2 (strategy sum ((t-1)/t)^2): `crates/theta-postflop/README.md` ("The fast DCFR").
- exploitability_fast within ~1e-6 pot, 3-8x faster: same README.
- Memory model 8 B/entry + exact node metadata + 150 B/node (16-bit 4 / 190), predicted 1016.4 vs measured 1014.5 MiB (0.2 %) on the 372,568-node Kh7d2c full tree; node metadata 172.1 MB in one chunk vs 241.5 MB in 2.2 M allocations; tree build 0.122 s, tree-alone peak 200.4 MB (was 274.6): `results/memory2_2026-12-15/README.md` ("Before and after", "Memory estimate (recalibrated)").
- K72r 1.58 M nodes, 550 M entries, 4.4 GB storage; resident 4,437 MiB = 4.65 GB ("4.7 GB") after the node arena (4,507 MiB after the row arenas) vs 5,177 MiB = 5.4 GB with per-node vectors, ~1.1 M vectors rounded by the allocator: `results/memory2_2026-12-15/README.md`, `results/layout_2026-12-15/README.md`, `results/pf_perf_2026-12-15/README.md` (memory breakdown).
- Shared preflop tables (177 MB mapped; warm load 0.030 vs 0.200 s; 4 x FGS 1104 -> 128 MB private; 4 x nash6 wall -30 %, 85 MB three-way table): `results/memory2_2026-12-15/README.md` ("Before and after").
- One evaluator, 5-6 ns per hand vs 30-53 ns / 200 ns, all 156,742,040 5-7-card hands equal to every replaced evaluator: `results/refactor_phase1_2026-12-16/README.md`, `scripts/eval-exhaustive.sh`.
- Terminal changes: f64 showdown to the final value, 12 % faster per showdown; four fold banks −30 % per fold; shared fold/call sweep; K72r CPU −15 %; values within 0.0014 % pot: `results/pf_perf_2026-12-15/README.md`. GTOpen's cancellation report: github.com/MatthewPDingle/GTOpen PR #219.
- Paired / trips isomorphism counts (7c7dAh 37 / 1,476; 7c7d7h 25 / 744; full 49 / 2,352), turn-created symmetries: `crates/theta-postflop/tests/iso_paired.rs`, `results/pf_perf_2026-12-15/README.md`.
- GPU on the game's arenas, bit-identical, small flop 1.03 vs 2.05 GB: commits 33add89 and 1008ce2, `results/layout_2026-12-15/README.md`.
- LP oracle (KK/65s vs QQ, value 75, 12 variants, 3,000 iterations, 0.01, 1e-3 chips): `crates/theta-postflop/tests/oracle.rs`, `results/pf_perf_2026-12-15/README.md`.
- Table 2 (isomorphism): `results/engine2_2026-12-14.md` §1 (all values).
- flop_small peak 1.23 → 0.67 GB with 16-bit: `results/engine_2026-12-14.md` item 10.
- Stochastic rounding: 150 iterations, 0.05 %, 0.13 % at 600, 0.0101 vs 0.0093 at 800, +30 % time, ~500 iterations (sums only), 2 % pot realize solves, recommended below ~0.1 %: `results/stochastic_rounding_2026-12-14/README.md`. Figure 2 data: `results/stochastic_rounding_2026-12-14/turn_srp_800.tsv`.
- NEON ±5 %, fused 1-5 %, f16 below 0.15 %: `results/kernel_2026-12-14.md` §3-4.
- Pruning: work 0.87 (13 % fewer terminal evaluations), revisit 10, river to 0.05 % 290 vs 165: `results/kernel_2026-12-14.md` §2.

## §4.2 Multiway
- Table 3 (evaluators, 363/188/145 combos, 0.11/2.0/3.4 ms etc.): `results/multiway_2026-12-14.md`; 0.077 ms: `results/engine2_2026-12-14.md` §2.
  - Stale since 2026-12-16 (the .tex is unchanged, Kevin to decide): new kernels, `results/multiway_kernel_2026-12-16/README.md` (`kernel.txt`): river_srp3, every terminal of a walk after 10 iterations, one thread, reference -> new: chip-EV 3-way showdown 23.9 -> 14.0 us, semi-separable ICM 205 -> 32.8 us, PKO 190 -> 29.1 us, folded-traverser ICM 63.9 -> 11.1 us; the O(52n) / O(100n) bounds of the text become O(n (1 + (n_j + n_k) / 12)). Answers of the standard spots identical.
- Table 4: river_srp3, river_srp3_icm, river_srp3_pko, turn_srp3, turn_srp3_icm, river_limp4: `results/multiway_2026-12-14.md` (Solves table); monotone and rainbow flops (244,668 / 837,300 decisions, 0.69 / 2.31 GB, 0.195 % at 100, 20.9 % after 10, 3,420 CPU s, 848 s, 5-6 min, 11 GB): `results/engine2_2026-12-14.md` §2.
- Ante structure (pot 9 bb, BB ante 1 bb on top, 97.5 behind): `results/multiway_2026-12-14.md`.
- 3.5x fewer decisions monotone: `crates/theta-multiway/README.md`.
- 16-bit 0.26 vs 0.29 %: `results/multiway_2026-12-14.md` (river_srp3_16bit).
- MCCFR vs DCFR (1.34 vs 2.13 at ~10-12 s; 0.59 vs 0.29 at ~24-29 s; ~15 CPU s crossover): `results/multiway_2026-12-14.md` (Algorithms).
- Tiny spot 1.17 / 1.24 / 1.67 / 4.8 % after 4000: same.

## §4.3 Payoffs
- ICM 9 players 38 µs → 2.5 µs per state: `results/batch_2026-12-14.md`.
- MTT ICM HRC exact below 100 others; DE-ICM ~1e-13: `crates/theta-payout/src/mtt_de.rs` header.
- GPU FGS rejected, strategies moved up to 0.21: `results/batch_2026-12-14.md`.
- Rake formula: `crates/theta-postflop/README.md` ("Payoffs").
- Milestone satellite: `crates/theta-payout/src/satellite.rs`, `docs/USAGE.md` §6.
- Table 5 (FGS batching, all times, stacks, payouts, blinds, BB ante): `results/batch_2026-12-14.md`.

## §4.4 Monte Carlo
- 1024/256/256 buckets: `docs/reference/solver.md` ("Monte Carlo engine").
- ~1 GB baseline memory: `results/mc_cache_2026-12-14.md`.
- Table 6 and text (3.84, 2.20, 2.37, 1.66, SDs, wall times; 8.74, 7.14, 5.90, 4.93; 1.03, 0.68, 0.69, 0.58; 183, 197, 497, 606 s; 8.35/6.67/5.59/4.74; 18.6M, 44M, 1.9x, 1.45x; +19-22 % CPU per deal; 1.5x, 1.2x): `results/mc_cache_2026-12-14.md` §1.

## §4.5 Bunching
- 64 streams, exact up to 3 folded: `results/bunching_2026-12-14.md` (Design).
- Errors 0.0014 (separable sampled 4e6), 0.0095 (groups 3+3), effect 0.137: same (accuracy table).
- 0.000 / 0.001 / 0.015 % pot (check-down vs postflop-solver): `crates/theta-postflop/README.md` ("Bunching", Checks).
- −0.075 to +0.039 bb, under 1.5 % pot, Ah8d4c c-bet 87.3 → 94.0 %: `results/bunching_2026-12-14.md` (Play takeaway).
- Separable ~5x, marginal 1-1.5x and within 0.002 bb, exact 70-150x: same ("Methods" table).

## §4.6 GPU
- Table 7: `results/finish_2026-12-14.md` §1.
- 64 threads per terminal: `results/engine2_2026-12-14.md` §3.
- 12 bytes per entry, 2.15 vs 0.72 GB: `crates/theta-postflop/README.md` ("GPU (Metal)"), `results/finish_2026-12-14.md`.
- Loaded turn 4.1 ms vs 7-21 ms: `results/finish_2026-12-14.md` (note under table).

## §4.7 Tuning
- 3 % threshold, 3x MC spread, 326.9 s, defaults optimal, GPU 3.3-4.6x / 0.6-0.7x, threads.fgs 5 at 1.19x: `results/tune_2026-12-14.md`.

## §4.8 RNR and WHY
- Table 8 (10.28/3.59/3.59/0.0012; 10.00/8.40/8.41/0.0034; 9.59/8.67/8.67/0.0034; 0.41 of 0.69; 300 iterations; spot): `results/gtopen_2026-12-14/README.md`.
- Eight parts, 1e-3 check: `crates/theta-postflop/src/why.rs`, `results/gtopen_2026-12-14/README.md`.

## §4.9 Play
- d = 0.10 min(1, SPR/6) preflop, 0.06 flop; 0.1 % human floor; 0.5 % / 85 % of 3 s; matrix DCFR (1.5, 0, 2); 1 % tremble: `docs/reference/play.md`, `crates/theta-preflop/src/play_matrix.rs` header.
- Table 9 and times (50-1,600 ms; 300-11,500; 1,300-9,000): `results/play_2026-12-14.md` (Round 2).
- Depth-limited flop 11.4 / 7.4 / 4.7 / 4.4 %; full tree 0.9-1.5 GB, 41-106 s; SPR 3, pot 500, 1500 behind: `results/play_2026-12-14.md`, `results/play_2026-12-14/depth_limited_flop.txt`.
- Latency 1.71 s / 91 / 0.54 %; 2.19 s / 121 / 1.14 %; 0.14 s / 171 / 0.47 %: `results/play_2026-12-14.md`.
- Self-play −6.3 ± 154.7 bb/100; ~6,000 hands for ±100 bb/100: same.

## §4.10 Continuation
- 2-4 players, 10-12 sweeps, tolerances 1e-4 / 2.5e-4, 60 steps, 1,711 states, ~15 s on 4 threads: `docs/reference/solver.md` ("Continuation values").

## §4.11 Realization and leaf net
- 44 flop classes, 31 inputs, two tanh layers, ~5k weights, Adam: `docs/reference/leafnet.md`.

## §5 Experiments
- Table 10 spot definitions (432/333 combos, pots, stacks, bets, ICM structure, BB ante on top): exp (E2 Setup), `results/kernel_2026-12-14.md`.
- Table 11 (iterations to 0.3 %): exp, E2 first table (rows dcfr ... ireg-prm+, dcfr/li, dcfr+/li).
- Figure 3: `results/experiments_2026-12-14/iters_turn_srp.tsv`, `iters_icm_turn.tsv` (extracted to `docs/paper/data/`).
- Table 12 (times, RSS): exp, E2 time table and E3 time table.
- E2 text: 1.24-2.4x, 8x, 30-35 %, 40 %, within 5 %, river_polar 20 / 0.001 % in 40-80 / >2000, IREG 36 % at 400, river_srp3 200/225/300/300 and 2.7 %: exp E2.
- E3 text: 0.78-1.47x, 19.5 → 9.8 MB, 0.53-0.55x, 1.15x, 1.46-1.49x, 1.68x, 0.83-0.99x, 1-2 % at 2000, 3-way 250 vs 350: exp E3.
- Table 13 (E4 gains) and 0.05 %, 0.14 % CFR+ flat from 1000: exp E4.
- E5: 22,619 samples vs ~1,000, < 4 %, 1.04x, 1.3x target: exp E5.
- Table 14 (ICM Out! reproduction: $8,924/$9,036, 15.9/14.08 %, 29.8/32.42 %, $146/$214.33, 2,413/2,433 of 2,838, 897/903 of 946; 946 states; 11 sweeps, 1,100 s on 5 threads; $246): exp E1.
- Table 15 (FT losses) and discretisation $0.13/$2.39, $0.31/$9.1; $0.015 per $100: exp E1.
- Table 16 and K72r text (230/270 it., 224.2/328.2 s, 0.004 %, 0.175/0.252 %, 0.288/0.277 %, 26.084/26.089 %, 1.46x, 0.97/1.22 s per iteration, load 16-30; flop_twotone 120/25.5 vs 100/21.6, 0.005 %, 0.141/0.135; flop_mono 110/9.3 vs 100/9.2, 0.006 %; turn_srp 120/1.3 vs 140/1.7, 0.549/0.170; quiet window 0.144-0.152 vs 0.154-0.163, 0.78 vs 0.92; 10.0 G vs 10.9 G; 1.00 vs 1.35 GB; 182.5 s earlier run): `results/engine_2026-12-14.md`; flop_mono: `results/engine2_2026-12-14.md` §1; value diffs 0.007-0.074 %: `results/kernel_2026-12-14.md` §1; 116.5 s idle: exp E3 table.
- Engines agree on AcTc6c (24.99 % each, 0.008 / 0.033 bb): `results/referee2_2026-12-14/README.md`.
- Octopi setup (6,051 spots, 100M deals, ante 0.125 on top, 193 s, BB vs UTG 60.7 vs 65.7, ~1 point on opens, gap 1.54 by compare.js): `results/octopi20_2026-12-14/README.md`.
- Referee (0.72 / 0.74, 19 classes, 14.8 %, −33 mbb, 1,755 flops, 44 flops): `docs/DESIGN.md` ("Result: referee test"); richer tree 0.71-0.73, 0.03-0.1 bb, 10-12 hands: `results/referee2_2026-12-14/README.md`.
- Table 17 (buckets / realization runB / leafnet / Octopi frequencies; gaps 1.43, 2.72, 2.66, 2.33; 47 min, 4.5 GB; 5 x 48, 204 spots, 1,098 s, 282 MB): `results/leafnet_2026-12-14/README.md` (Octopi table), `results/realize2_2026-12-14/README.md` (benchmark tables).
- 75.1 %, 73.2 %, 0.003 of pot, SB raise 1 % vs 20 %: `results/realize2_2026-12-14/README.md`.
- Leaf net 0.315 held-out, floor ~0.30, bias +0.054, RMS 0.097; learning curve BB 0.083 / 0.063 / 0.080 at 64 / 110 / 204; 3-5 spots per minute: `results/leafnet_2026-12-14/README.md`.

## §6 Comparison (Table 18)
- All feature cells: the published comparison page (artifact Avp3GXL6mazB6mP5QWrvJF, "theta and the Solver Field", 14 Dec 2026) and its listed sources. RocketSolver v1.16.1, "entropy", "next on the list"; GTO Wizard up to 9 players; Octopi 34 solves, 524 spots, 1,755 flops, 14,612 ICM solves; GTO Lab 3-9 players; GTOpen v1.42; postflop-solver stopped Oct 2023. Prices omitted. theta rows: `README.md`, sections above.
- postflop-solver "exploitability" (accuracy reported): theta-check logs in `results/engine_2026-12-14.md` (postflop-solver's exploitability 0.277 %).

## §7 Limitations
- 0.5-2 GB, ~6-20 min, ~11 GB: `README.md`, `results/engine2_2026-12-14.md`; ~3 CPU-minutes per iteration (183 CPU s): `results/realize2_2026-12-14/README.md` §3.
- 204 training spots: `results/leafnet_2026-12-14/README.md` (204 spot lines, 172 distinct positions: the 8 cost-benchmark spots were solved 5 times each; no held-out position was trained on, `results/leafnet_heldout_2026-12-15/README.md`).
- 4-11 % flop loss: `docs/reference/play.md` (Measured).
- `.cfr` load bug: `results/iso_api_2026-12-14.md` ("Found, not fixed").

## §8 Reproducibility
- Commands: `results/kernel_2026-12-14.md`, `results/stochastic_rounding_2026-12-14/README.md`, `docs/PLATFORMS.md` (GPU), `results/multiway_2026-12-14.md`, `results/batch_2026-12-14.md`, exp, `results/octopi20_2026-12-14/README.md`, `results/tune_2026-12-14.md`, `docs/USAGE.md` §15.
- Defaults: runouts 8, separable bunching with 4M samples (`DEFAULT_SAMPLES`), stochastic rounding off, isomorphic API builds: `docs/reference/solver.md`, `crates/theta-postflop/README.md`, `results/iso_api_2026-12-14.md`.

## Unverified bibliographic details
- Checked against the arXiv abstract pages (2026-12-15): titles and authors of 2601.17131, 2510.04407, 2609.11923, 2503.12770,
  2611.36410 and 2608.09586.
- Sychrovský et al. (2504.18868): only the first author is given; the full list (Sychrovský, MacQueen, Wright, Solinas, Wang,
  Sturtevant, Bowling) is known but first names are not recorded.
- Venues and page numbers of the classic papers (CFR, CFR+, DCFR, PCFR+, RNR, decomposition, safe subgame solving, max-margin, DeepStack,
  Libratus, Pluribus, ReBeL, LBR, MacQueen & Wright, Harville, Ganzfried & Sandholm, Hart & Mas-Colell, Abou Risk & Szafron, MCCFR,
  VR-MCCFR, regret-based pruning, Johanson et al. 2013, Tammelin et al. 2015) are from the author's knowledge, not from the project files;
  check them before submission.
