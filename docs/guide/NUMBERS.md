# Numbers used in the guide (theta_solver.tex) and their sources

Carried over from the research paper (retired 2026-12-20, merged into the guide); the guide's own appendix "Where the numbers come from" lists the sources of the 2026-12-20 material.

Paths are relative to `theta/`. "exp" = `results/experiments_2026-12-14.md`.

## Abstract and introduction
- 113 s vs 164 s (K72r to 0.3 % pot), back to back, idle machine (2026-12-15 update): `results/pf_vs_psolver_2026-12-15/README.md` and `check_k72r_quiet.txt` (112.6 s / 163.9 s, 230 / 270 iterations, 0.286 / 0.277 %, OOP 26.083 / 26.089 %, value diff 0.006 %, per-hand 0.183 / 0.323 %). Earlier loaded pair 224.2 s / 328.2 s: `results/engine_2026-12-14.md`.
- O(52n) chip EV, O(100n) ICM three-way evaluators: `crates/theta-multiway/README.md` ("Showdown with three-way card removal").
- 1.45-3x fewer deals with runouts: `results/mc_cache_2026-12-14.md` (3x push/fold; 1.9x / 1.45x 8-max).
- 2.4-7.3 % → 0.04-0.11 % of pot (safe re-solving): `results/play_2026-12-14.md`, `results/play_2026-12-14/safe_resolving.txt`.
- six CFR variants (sapcfr+, apcfr+, apdcfr+, sapdcfr+, iro-prm+, ireg-prm+): exp, E2.
- GPU 4.7-8.3x with exact bunching: `results/finish_2026-12-14.md` §1.
- 14.5-million-node flop tree (14,530,320 nodes), 76 GB of regrets and averages in f32 (38.14 G + 38.14 G = 76.3 GB), 9.0 GB of regrets (8.956 GB) and 9.2 GB in all (9.171 GB) in compact with both levers: `results/speed_pass_2026-12-17/README.md` (§1 tables), `results/compact_river_2026-12-19/README.md` (Estimates).
- Compact rivers and turns 1.4-2.5x on the GPU (river_srp 1.43x, river_big 2.50x, turn 1.37x): `results/gpu_subtree_compact_2026-12-19/README.md` (Measurements).
- GTO Wizard turn spot (three solvers agree, both river sizes close most of the gap): `results/k72_gtow_gap_2026-12-19/README.md`.
- 6-bit river codes faster per iteration, higher floor: branch `theta-exp-6bit`, `git show theta-exp-6bit:theta/results/exp_6bit_2026-12-19/README.md`.

## System overview (§3)
- "1,100 tests": full suite on main after refactor phase 1 (76871b5, 2026-12-16): 1,100 passed, 0 failed, 14 skipped under cargo-nextest; `results/refactor_phase1_2026-12-16/README.md`. Earlier "more than 1,000": 1,073 on main 22e399b (`results/layout_2026-12-15/README.md`).
- Multiway CPU-time estimate ±30 %: `crates/theta-multiway/README.md` ("Estimate before solving"; the crate is now theta-postflop's `multiway` module). Heads-up memory: §4.2 below.
- Memory limit default (the without-swap figure, at least RAM / 8): `results/arena_storage_2026-12-18/README.md` §D.
- Determinism of stochastic rounding, GPU cuts, fixed-share split: `crates/theta-postflop/src/fp8.rs` header, `results/gpu_subtree_2026-12-18/README.md` (bit-identity test), `results/gpu_xplat_2026-12-19/README.md`, `results/gpu_both_2026-12-19/README.md` (`split_is_bit_identical_across_runs`).
- Five hosted platforms (Linux x86_64 / arm64, macOS arm64 / x86_64, Windows): `results/mem_xplat_2026-12-19/README.md`; software Vulkan adapters: `results/gpu_xplat_2026-12-19/README.md` (CI; it also measured DirectX 12, dropped 2026-12-25, `results/drop_dx12_2026-12-25`).
- Crate layout (Figure 1, Table 1): `docs/ARCHITECTURE.md` ("Layers and crates").
- `.theta` sizes 280.7 / 119.4 / 39.1 MB, 149,929 nodes; round trip exact: `docs/reference/solver.md` ("theta's save format").
- 818,805 triples, 13 outcomes: `docs/reference/solver.md` ("Data files").
- HRC agreement 2-9 players, zero difference; java Math exp/ln/pow: `docs/reference/solver.md` ("How it is checked", "Monte Carlo engine").
- Machine (M3 Pro 5P+6E, 14-core GPU, 18 GB): `CLAUDE.md`, `results/tune_2026-12-14.md`.
- Load averages 7-100: `results/play_2026-12-14.md` (7-19, 10-40), `results/multiway_2026-12-14.md` (20-100).
- Medians of 3 rotated repeats after warm-up: exp (header).

## §4.1 Heads-up kernel
- DCFR alpha 1.5, negative x 0.5, gamma 2 (strategy sum ((t-1)/t)^2): `crates/theta-postflop/README.md` ("The fast DCFR").
- exploitability_fast within ~1e-6 pot, 3-8x faster: same README.
- Node metadata 172.1 MB in one chunk vs 241.5 MB in 2.2 M allocations; tree build 0.122 s, tree-alone peak 200.4 MB (was 274.6): `results/memory2_2026-12-15/README.md` ("Before and after"). 16-byte handles, shared action lists, K72r metadata 172.1 -> 133.0 MB: `results/arena_storage_2026-12-18/README.md` (B, "Threads" paragraph). The old per-node memory model (150 B/node) is no longer in the paper.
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

## §4.2 Compact storage and storage selection (new 2026-12-19)
- GTO Wizard-exact Ks7d2c tree: 14,530,320 nodes, 9,534,642,804 entries, 99.35 % on the river, regrets + sums 38.14 G + 38.14 G (f32) and 19.07 G + 19.07 G (16-bit), rainbow so isomorphism saves nothing; tree description (menus, raise levels, allin_commit 0.65): `results/speed_pass_2026-12-17/README.md` §1.
- 8-bit code (4+4 bits, top code 1.875, 2^-15, steps 3.1-6.3 %, 19 random bits, seed from length / scale / first / last values, per-hand guard): `crates/theta-postflop/src/fp8.rs` header; guard spike 5.3 % vs 0.18 % vs f32 0.17 % (turn_srp, iteration 200), emulation table (8-bit linear 0.492 % at 400 vs f32 last iterate 0.055 %; 8-bit log 0.073 %): `results/speed_pass_2026-12-17/README.md` §1.
- Spike guard (checks twice as close, grace a quarter of the limit, flag): `results/spike_guard_2026-12-18/README.md`.
- Accuracy sweep (six spots, GTOW MTT 40.125, ante 0.125 from every player from the stack; range EVs 0.055 / 0.041 % vs f32, 0.009 % vs low_memory; 1.8 (5.1) and 0.54 points; up to 8.7 points vs f32; small frequencies 0.1-3.4 % -> 0-1.1 %, kept ones within 0.1-0.7): `results/compact_accuracy_2026-12-18/README.md`.
- 35 % per iteration over low_memory (0.480 vs 0.355 s, lighter flop): `results/speed_pass_2026-12-17/README.md` (Time).
- Levers: 8.1 % of hands from a flop root; 11.33 GB (rows 9.725, metadata 1.509) -> 9.171 GB (rows 8.956, metadata 0.116); build peak 0.156 GB; bit-identical share tests; Table 3 (peak RSS 443.9 / 419.1 / 401.6 / 380.4 MB and 1714.5 / 1603.6 / 1516.2 / 1403.4 MB; time +0.4 / +6.4 / +2.7 / +8.2 % and +0.1 / +7.0 / +3.5 / +10.2 %; 20 and 6 iterations); time to accuracy (same iterations, trim 0 % / +4.8 %); first merge 4-11 % slower (turn +4.4 / +5.5 %, flop_small +7.7 / +7.3 %, flop_light +10.0 / +10.7 %); choose_levers order: `results/compact_river_2026-12-19/README.md` (Estimates, "Levers on demand", "Each lever alone", "Time to accuracy", "The A/B after").
- Storage auto (f32, 16-bit, compact): `crates/theta-study/src/spots/storage.rs` header.
- Memory estimate parts (2 KB per thread and hand, 256 B on a river, 13 / 23 MB, 2 B per node): `results/arena_storage_2026-12-18/README.md` B.5; Linux 21 MB + 5 MB per thread; macOS / Linux cgroup / Windows available figures; 68 runs at or under the estimate (run 4); M3 Pro peaks 0.987-1.012 of the estimate on turns and flops: `results/mem_xplat_2026-12-19/README.md`; macOS calibration by incompressible allocation: `results/arena_storage_2026-12-18/README.md` §D.

## §4.3 Multiway
- Table 3 (evaluators, 363/188/145 combos, 0.11/2.0/3.4 ms etc.): `results/multiway_2026-12-14.md`; 0.077 ms: `results/engine2_2026-12-14.md` §2.
  - Stale since 2026-12-16 (the .tex is unchanged, the owner to decide): new kernels, `results/multiway_kernel_2026-12-16/README.md` (`kernel.txt`): river_srp3, every terminal of a walk after 10 iterations, one thread, reference -> new: chip-EV 3-way showdown 23.9 -> 14.0 us, semi-separable ICM 205 -> 32.8 us, PKO 190 -> 29.1 us, folded-traverser ICM 63.9 -> 11.1 us; the O(52n) / O(100n) bounds of the text become O(n (1 + (n_j + n_k) / 12)). Answers of the standard spots identical.
- Table 4: river_srp3, river_srp3_icm, river_srp3_pko, turn_srp3, turn_srp3_icm, river_limp4: `results/multiway_2026-12-14.md` (Solves table); monotone and rainbow flops (244,668 / 837,300 decisions, 0.69 / 2.31 GB, 0.195 % at 100, 20.9 % after 10, 3,420 CPU s, 848 s, 5-6 min, 11 GB): `results/engine2_2026-12-14.md` §2.
- Ante structure (pot 9 bb, BB ante 1 bb on top, 97.5 behind): `results/multiway_2026-12-14.md`.
- 3.5x fewer decisions monotone: `crates/theta-multiway/README.md`.
- 16-bit 0.26 vs 0.29 %: `results/multiway_2026-12-14.md` (river_srp3_16bit).
- MCCFR vs DCFR (1.34 vs 2.13 at ~10-12 s; 0.59 vs 0.29 at ~24-29 s; ~15 CPU s crossover): `results/multiway_2026-12-14.md` (Algorithms).
- Tiny spot 1.17 / 1.24 / 1.67 / 4.8 % after 4000: same.

## §4.4 Payoffs
- ICM 9 players 38 µs → 2.5 µs per state: `results/batch_2026-12-14.md`.
- MTT ICM: DE-ICM above 20 players left, HRC's exact integral up to 20; DE-ICM ~1e-13: `crates/theta-payout/src/mtt_de.rs` header, `DE_ICM_ABOVE`.
- GPU FGS rejected, strategies moved up to 0.21: `results/batch_2026-12-14.md`.
- Rake formula: `crates/theta-postflop/README.md` ("Payoffs").
- Milestone satellite: `crates/theta-payout/src/satellite.rs`, `docs/USAGE.md` §6.
- Table 5 (FGS batching, all times, stacks, payouts, blinds, BB ante): `results/batch_2026-12-14.md`.

## §4.5 Monte Carlo
- 1024/256/256 buckets: `docs/reference/solver.md` ("Monte Carlo engine").
- ~1 GB baseline memory: `results/mc_cache_2026-12-14.md`.
- Table 6 and text (3.84, 2.20, 2.37, 1.66, SDs, wall times; 8.74, 7.14, 5.90, 4.93; 1.03, 0.68, 0.69, 0.58; 183, 197, 497, 606 s; 8.35/6.67/5.59/4.74; 18.6M, 44M, 1.9x, 1.45x; +19-22 % CPU per deal; 1.5x, 1.2x): `results/mc_cache_2026-12-14.md` §1.

## §4.6 Bunching
- 64 streams, exact up to 3 folded: `results/bunching_2026-12-14.md` (Design).
- Errors 0.0014 (separable sampled 4e6), 0.0095 (groups 3+3), effect 0.137: same (accuracy table).
- 0.000 / 0.001 / 0.015 % pot (check-down vs postflop-solver): `crates/theta-postflop/README.md` ("Bunching", Checks).
- −0.075 to +0.039 bb, under 1.5 % pot, Ah8d4c c-bet 87.3 → 94.0 %: `results/bunching_2026-12-14.md` (Play takeaway).
- Separable ~5x, marginal 1-1.5x and within 0.002 bb, exact 70-150x: same ("Methods" table).

## §4.7 GPU kernels
- Table 8 (breadth-first vs CPU): `results/finish_2026-12-14.md` §1.
- Breadth-first last-iterate and compact modes: `results/gpu_compact_2026-12-18/README.md`.
- Subtree kernel design (cut rule, 7 units under 2 / 250 under 11, 4n + 85 floats, 21.6 KB at 1326 hands, 32 KB, three / two barriers, 1.8 vs 29.6 MB), probes (about 3 us per sweep, 1.2-2 us per dispatch, 14 copies = one, about 60 us critical path, 42 sweeps, about 330 sweeps per core), Table 9 upper block (night gate, medians of 3): `results/gpu_subtree_2026-12-18/README.md`; 1.3-3.2x vs breadth-first: same.
- Table 9 lower block (compact rows; flop f32), flops 0.63-0.67x breadth-first, routing (subtree_slower), R8ROWS about 10 %: `results/gpu_subtree_compact_2026-12-19/README.md`.
- Shared plan, WGSL kernel (no subgroups, serial prefix sums, atomic flags, 26.7 KB, copies, 64-iteration submissions, one program per shape), lavapipe / WARP results (0.223199 vs 0.223199; turn mean gap 2.37e-3 vs 1.25e-3 / 5.77e-3; 0.35 tie entries), fast math 0.493 vs 0.145: `results/gpu_xplat_2026-12-19/README.md`.
- Split (design, calibration 2-8 over 0.05-0.95, Table 10 run5 and compact, 60 % of units at 74 % of the pass): `results/gpu_both_2026-12-19/README.md`; device both in postflop_solve (macOS + Metal feature, no locks or bunching, fits the memory limit; engine refusals: one unit, subtree refusal, copied rows; fallback to auto with the reason; not on wgpu): `crates/theta-study/src/spots/device.rs` (`both_refusal`, `choose_device`, `start`; theta-device-both-wire, main 8f5774a); report GPU worker: `docs/USAGE.md` (postflop_report `device`).
- 64 threads per terminal: `results/engine2_2026-12-14.md` §3.
- 12 bytes per entry, 2.15 vs 0.72 GB: `crates/theta-postflop/README.md` ("GPU (Metal)"), `results/finish_2026-12-14.md`.
- Loaded turn 4.1 ms vs 7-21 ms: `results/finish_2026-12-14.md` (note under table).

## §4.8 Tuning
- 3 % threshold, 3x MC spread, 326.9 s, defaults optimal, GPU 3.3-4.6x / 0.6-0.7x, threads.fgs 5 at 1.19x: `results/tune_2026-12-14.md`.
- Device classes (street / size 64 MB, 1 GB / feature, -lowmem, -compact; cpu, gpu, both with share; batch.device; never slower; format 2): `docs/USAGE.md` ("Auto-tuning" table, "Both"), `results/device_both_2026-12-19/README.md`.

## §4.9 RNR and WHY
- Table 8 (10.28/3.59/3.59/0.0012; 10.00/8.40/8.41/0.0034; 9.59/8.67/8.67/0.0034; 0.41 of 0.69; 300 iterations; spot): `results/gtopen_2026-12-14/README.md`.
- Eight parts, 1e-3 check: `crates/theta-postflop/src/why.rs`, `results/gtopen_2026-12-14/README.md`.

## §4.10 Play
- d = 0.10 min(1, SPR/6) preflop, 0.06 flop; 0.1 % human floor; 0.5 % / 85 % of 3 s; matrix DCFR (1.5, 0, 2); 1 % tremble: `docs/reference/play.md`, `crates/theta-preflop/src/play_matrix.rs` header.
- Table 9 and times (50-1,600 ms; 300-11,500; 1,300-9,000): `results/play_2026-12-14.md` (Round 2).
- Depth-limited flop 11.4 / 7.4 / 4.7 / 4.4 %; full tree 0.9-1.5 GB, 41-106 s; SPR 3, pot 500, 1500 behind: `results/play_2026-12-14.md`, `results/play_2026-12-14/depth_limited_flop.txt`.
- Latency 1.71 s / 91 / 0.54 %; 2.19 s / 121 / 1.14 %; 0.14 s / 171 / 0.47 %: `results/play_2026-12-14.md`.
- Self-play −6.3 ± 154.7 bb/100; ~6,000 hands for ±100 bb/100: same.

## §4.11 Continuation
- 2-4 players, 10-12 sweeps, tolerances 1e-4 / 2.5e-4, 60 steps, 1,711 states, ~15 s on 4 threads: `docs/reference/solver.md` ("Continuation values").

## §4.12 Realization and leaf net
- 44 flop classes, 31 inputs, two tanh layers, ~5k weights, Adam: `docs/reference/leafnet.md`.

## §5 Experiments
- Table 10 spot definitions (432/333 combos, pots, stacks, bets, ICM structure, BB ante on top): exp (E2 Setup), `results/kernel_2026-12-14.md`.
- Table 11 (iterations to 0.3 %): exp, E2 first table (rows dcfr ... ireg-prm+, dcfr/li, dcfr+/li).
- Figure 3: `results/experiments_2026-12-14/iters_turn_srp.tsv`, `iters_icm_turn.tsv` (extracted to `docs/guide/data/`).
- Table 12 (times, RSS): exp, E2 time table and E3 time table.
- E2 text: 1.24-2.4x, 8x, 30-35 %, 40 %, within 5 %, river_polar 20 / 0.001 % in 40-80 / >2000, IREG 36 % at 400, river_srp3 200/225/300/300 and 2.7 %: exp E2.
- E3 text: 0.78-1.47x, 19.5 → 9.8 MB, 0.53-0.55x, 1.15x, 1.46-1.49x, 1.68x, 0.83-0.99x, 1-2 % at 2000, 3-way 250 vs 350: exp E3.
- Table 13 (E4 gains) and 0.05 %, 0.14 % CFR+ flat from 1000: exp E4.
- E6 (6-bit): K72 estimate -2.16 to -2.36 GB, 9.17 -> 7.01 GB; 8-14 % cheaper iterations; s33 30-45 % more iterations (turn 158 vs 122, flop_small 136 vs 94); turn floor 0.092 % vs 8-bit 0.0528 % at 1,500; n33 0.60 % / 0.48 %; lin 0.1-0.6 %; s42 spike: branch `theta-exp-6bit`, `results/exp_6bit_2026-12-19/README.md` there (its GTO Wizard paragraph is superseded by `results/k72_gtow_gap_2026-12-19`).
- §5.8 GTO Wizard turn spot (40.125 bb, ante 0.125 from the stack, pot 8.5 / 36.5 behind, 1326 combos identical, 8 nodes within 0.07 bb; 75 vs 82.7 %; 3.58 / 4.92 vs 3.63 / 4.87; three solvers 0.019 / 0.047 / 0.020 %, 75.3 / 75.1 / 75.3 %, 3.581 / 4.919; lock 0.005 bb = 0.06 %; river menus table 75.3 -> 85.5 %; both sizes 82.1 %, 3.615 / 4.885, 4.6 vs 9.1 points, 233.7 / 187.7 vs 235.4 / 186.8; postflop-solver 82.4 %): `results/k72_gtow_gap_2026-12-19/README.md`.
- §5.8 exact tree (runout_bets, chip_unit 5 = 0.05 bb; rules repeating fixed menus bit for bit; 1,269 nodes read, nine lines = 99.5 % of the river reach, others on 3 rivers; 1,250 decisions match to the chip vs 743 of 1,110 differing before; one size per player per runout and line from {20,33,50,75,100} %, X-X river sizes by rank table; BB check 80.9 % (75.2 before) vs 82.7; EVs 3.609 / 4.891 vs 3.628 / 4.872; EV gap 0.55 -> 0.22 % of the pot; class gap 9.2 -> 4.7; 3.609 at 0.05 / 0.02 / 0.01 %, check 80.3 / 80.8 / 80.9; lock 0.001 bb = 0.013 %; BTN first-raise fallback 33 vs 75 % moves the root 1.2 points; flop not read): `results/gtow_exact_trees_2026-12-19/README.md`.
- Abstract "0.22 % of the pot, inside the library's accuracy target": same.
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
- theta row (storage, GPU platforms): §4.2 and §4.7 above. 16-bit storage in postflop-solver and GTOpen (stochastic rounding): `crates/theta-postflop/src/fp8.rs` header, `results/stochastic_rounding_2026-12-14/README.md`.

## §7 Limitations
- 0.5-2 GB, ~6-20 min, ~11 GB: `README.md`, `results/engine2_2026-12-14.md`; ~3 CPU-minutes per iteration (183 CPU s): `results/realize2_2026-12-14/README.md` §3.
- 204 training spots: `results/leafnet_2026-12-14/README.md` (204 spot lines, 172 distinct positions: the 8 cost-benchmark spots were solved 5 times each; no held-out position was trained on, `results/leafnet_heldout_2026-12-15/README.md`).
- 4-11 % flop loss: `docs/reference/play.md` (Measured).
- `.cfr` load bug: `results/iso_api_2026-12-14.md` ("Found, not fixed").
- NVIDIA L4 session without Vulkan: `results/gpu_cloud_2026-12-19_nvidia_l4_phase0/README.md`. RTX 4090 session (Vulkan works on driver 580.173.02; bench cut short, exit 124): `results/gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090/` (`exit_status.txt`, `raw/vulkan_diag.txt`), `results/gpu_cloud/ledger.tsv`. RTX 4090 timings (added 2026-12-20; also §4.7 "speed on discrete GPUs" and §6's GPU sentence):
  1.4-2.6x a 17-thread container CPU slice on river_srp, river_big, river_wide and the turn (0.07-0.09x on river_polar):
  `results/tune_any_machine_2026-12-19/README.md` ("Real NVIDIA data"); 0.6-1.2x a 20-thread Intel i5-13600K host
  (cpu/gpu 0.61-0.65 river, 0.91-1.02 river_big, 1.05-1.12 river_wide, 1.13-1.19 turn; river_polar 0.027-0.038), kernel
  tests 3 ok: `results/gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090_b/README.md` (table), `machine.txt`, `raw/tests.txt`;
  tune's choices (every measured class, river small and turn medium, on the CPU): `raw/tune.json`, commit 356dbde. GTO Wizard flop not solved, about 8 GB available: `results/compact_river_2026-12-19/README.md` ("Full run"), `results/compact_accuracy_2026-12-18/README.md` (Item 4). Library trees read one spot at a time, flop not read, raise fallbacks: `results/gtow_exact_trees_2026-12-19/README.md` (Remaining gap, Open).

## §8 Reproducibility
- Commands: `results/kernel_2026-12-14.md`, `results/stochastic_rounding_2026-12-14/README.md`, `docs/PLATFORMS.md` (GPU), `results/multiway_2026-12-14.md`, `results/batch_2026-12-14.md`, exp, `results/octopi20_2026-12-14/README.md`, `results/tune_2026-12-14.md`, `docs/USAGE.md` §15.
- Defaults: runouts 8, marginal bunching with 500k samples (`MARGINAL_SAMPLES`; separable 4M, `DEFAULT_SAMPLES`), stochastic rounding off, isomorphic API builds: `docs/reference/solver.md`, `crates/theta-postflop/README.md`, `results/iso_api_2026-12-14.md`; storage auto and levers: `docs/USAGE.md` ("Compact storage").
- New commands: `results/compact_river_2026-12-19/` (ab_levers.sh, estimates.sh), `results/mem_xplat_2026-12-19/README.md` (mem_probe), `results/gpu_subtree_2026-12-18/bench.sh`, `results/gpu_both_2026-12-19/bench.sh`, `results/gpu_xplat_2026-12-19/README.md` (wgpu tests), `results/k72_gtow_gap_2026-12-19/README.md`.

## Unverified bibliographic details
- Checked against the arXiv abstract pages (2026-12-15): titles and authors of 2601.17131, 2510.04407, 2609.11923, 2503.12770,
  2611.36410 and 2608.09586.
- Sychrovský et al. (2504.18868): verified 2026-12-20 against the arXiv abstract page; all seven authors now given in arXiv's
  order (Sychrovský, Solinas, MacQueen, Wang, Wright, Sturtevant, Bowling). No venue on arXiv.
- Inariba 2026 (2610.06028): title and sole author verified 2026-12-20 against the arXiv abstract page (submitted 5 Oct 2026).
- Venues and page numbers of the classic papers (CFR, CFR+, DCFR, PCFR+, RNR, decomposition, safe subgame solving, max-margin, DeepStack,
  Libratus, Pluribus, ReBeL, LBR, MacQueen & Wright, Harville, Ganzfried & Sandholm, Hart & Mas-Colell, Abou Risk & Szafron, MCCFR,
  VR-MCCFR, regret-based pruning, Johanson et al. 2013, Tammelin et al. 2015) are from the author's knowledge, not from the project files;
  check them before submission.
- Verified 2026-12-20 (were from the author's knowledge, added 2026-12-19):
  - Gupta et al. 2015: proceedings.mlr.press/v37/gupta15.html: title, the four authors, ICML 2015 (PMLR volume 37), pages
    1737-1746 all as written; PMLR series, volume and URL added.
  - Micikevicius et al. 2022: arxiv.org/abs/2209.05433: title and all 15 authors in order as written; submitted 12 Sep 2022, no
    venue on arXiv; URL added.
  - wgpu: github.com/gfx-rs/wgpu: tagline "A cross-platform, safe, pure-Rust graphics API" as written; MIT or Apache-2.0;
    native backends Vulkan, Metal, D3D12 and OpenGL (OpenGL added to the note); version 31.0.1 from Cargo.lock.
- Other entries checked 2026-12-20 for year / venue / volume against well-known publication data: no errors found (Zinkevich et al.
  is NIPS 20, held 2007, proceedings dated 2008, kept as written).
