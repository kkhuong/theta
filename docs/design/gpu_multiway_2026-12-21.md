# 3-player postflop on the GPU: design note (2026-12-21; the Metal version is built)

## As built (Metal)

The rest of this note is the plan as approved. What the code does differently, and why:

- **Terminals** use per-card exclusive prefix sums in GPU memory, not psi / phi tables in threadgroup memory (staging in
  threadgroup memory measured slower). Two kernels: `term` for two or fewer hands live, where the sum over 52 cards
  shrinks to the folded range's hands touching the traverser's, and `term3` for three. A static table gives each
  strength group's place in every card segment, in place of binary searches.
- **One dispatch per depth and kernel**, not one for the whole tree: value rows of depths two apart share memory, so a
  terminal must be valued in its own depth's turn.
- **Double-float** is the default for the terminal sums; compensated f32 (`THETA_GPU3_DF=0`) is for experiments.
- **Suit isomorphism** is kept (no expansion to the full tree); suit twins are kept equal by `tie`, a kernel after `rm` and
  `avg` that copies one twin's strategy to the others (only for trees with twins; since 2026-12-24); 16-bit games are decoded to f32 on the GPU.
- **ICM, bounties, FGS** (phase 2 below) were built on 2026-12-24: a kernel of their own, `pairs`, adds what the order of the
  opponents' hands is worth to the chip-EV kernels' values (results/3way_icm_gpu_2026-12-24).
- **Nodelocks and timed unlocks** (2026-12-25, results/nodelock_gpu_2026-12-25; the lock rows, the best response and the unlocks follow branch
  `theta-3way-nodelocks`): kernels of their own, so that a solve without locks runs what it ran before. `hold` writes the locked
  rows over the strategy rows after `rm` / `avg` and `tie`; `hold_best` values the locked hands of a best response by their
  rows, after `up` of the depth; `held` reads the rows back at the end of every pass and the host compares them with the game's
  locks. The table, its lists and its proof (`gpu_multiway_plan/locks.rs`) know no number of players.
- **Not built**: 16-bit rows on the GPU (a 16-bit game is decoded).

Results and the list of what is left: `results/gpu_3way_2026-12-21/README.md`.

## The plan

Approved on 2026-12-21, after GPU nodelocking: native Metal first, then CubeCL (no wgpu). **Tuning is part of done**:
the job ends when the tuned GPU version beats the tuned 3-way CPU engine (branch theta-3way-speed) on every class
`auto` sends to the GPU. No kernel code before the nodelocking branch (theta-gpu-parity) is merged. The CPU 3-way engine
(`theta_postflop::multiway`) is being tuned bit-identically on theta-3way-speed: this work reads it, never edits it.

## Why, and the bar

- **Leaf-net labels** (results/leafnet3_2026-12-20): the chosen label tree (flop b33, turn and river check or all-in)
  costs 23 CPU s per iteration, 474 MB of 16-bit state on average (1.3 GB at most), ~1,225 hands over three players.
  The heads-up net's tree (turn b75) costs ~110 CPU s per iteration and was dropped for cost: the GPU could bring it
  back.
- **3-way solves in the app.**
- **Results**: as the CPU 3-way solve within principle 8's bar: each player's best-response gain and the EVs within
  the GPU tests' bar (0.2 % of the pot after the same iterations); per-hand readouts from the CPU's f64 evaluation of
  the written-back strategy, as heads-up (gpu_lock_tests::gpu_readouts_are_the_cpus_f64_evaluation).
- **Speed bar, two cases**:
  - App solve: wall time against all cores. `auto` / `theta tune` route by measured class, as heads-up.
  - Label data: throughput. The data runs one solver thread per worker, so a GPU worker adds capacity if its host
    side takes under one core. It does not have to beat 11 cores, only add spots per hour (measured, not assumed).

## Where the time goes

`solver::estimate`'s work model: per terminal and traverser 0.38 x (52 n_trav + 3 n_opp) units, decisions 0.2 x
actions x hands. Terminals dominate, so the GPU must do the **showdown and fold evaluators** well; regret matching and
the reach/value passes are heads-up's with a third reach row.

## Kernel plan (Metal, breadth-first first)

1. **Host plan**: `subtree_plan`'s flattening (pre-order, levels, node tables) with a player count. Each node carries
   its acting player (0-2). The down pass carries three reach rows. Alternating updates: one up/down per traverser,
   three per iteration, as the CPU.
2. **Decisions**: heads-up's `rm` / `up` with the player index generalised. Nodelocking uses the same lock table
   (`subtree_plan::lock_entry`).
3. **Chance**: card removal for three players (per-card hand lists), the chance factor, the sum over children.
4. **Terminals**: one threadgroup per terminal and traverser (each player's ~400 hands fit threadgroup memory: why
   breadth-first before subtree).
   - *Two live players* (`two_way`: a fold, or one opponent folded): per-card masses by a scan (heads-up's fold),
     then each hand O(1) plus a gather over the ~4 n / 47 opponent hands touching it.
   - *Traverser folded*: a constant payoff times the opponents' disjoint-pair mass (per-card masses of both plus the
     shared-pair term).
   - *Three-way showdown, chip EV* (`sweep_u`), the main work: the sequential sweep becomes segmented prefix sums in
     strength order per opponent and class. From them the per-card psi / phi tables (52 x 3 classes) are built in
     threadgroup memory, then each hand does O(1) plus a gather over its touching hands. A hand changes class at most
     twice, so these are three masked scans.
   - *ICM / bounties / FGS* (`semi`, `folded_showdown`, `PairSweep`): phase 2. Until then they are refused with the
     reason and solve on the CPU. The labels are chip EV.
   - *4 players*: CPU.
5. **Precision**:
   - The CPU keeps these sums in f64 and snaps values under 1e-12 of the terminal's scale to exactly 0, so that fully
     blocked hands tie exactly (without it tiny spots drifted apart).
   - Three-way inclusion-exclusion cancels far more than heads-up (products of masses minus touching-pair
     corrections), so plain f32 is a real risk here.
   - The terminal kernel gets f32 and double-float (TwoSum) accumulators behind a compile flag. Both are tested
     against the CPU kernels at every terminal with random reaches, as `kernels_match_reference_wide_ranges` (1e-6
     of the largest value).
   - f32 is kept only if it passes. The zero snap is set from the accumulator's noise floor, not 1e-12.
6. **Storage**: phase 1 uses f32 rows (474 MB of 16-bit is ~950 MB of f32; the largest label spot, 2.6 GB, fits the
   18 GB). The 3-way 16-bit format (i16 / u16 with one scale per decision, refreshed every iteration) needs a
   per-decision max reduction on the GPU: phase 2, on top of the CubeCL storage agent's rows16.
7. **Isomorphism**: phase 1 expands the tree (as CubeCL heads-up). The subtree kernel's mirror tables come later if
   memory needs them.
8. **CubeCL**: the same host plan and terminal algorithm as `#[cube]` functions after Metal passes. NVIDIA on Runpod,
   with the cost stated first.

## Tests (before any timing)

- Every terminal kind against `Terminal::eval` / `eval_reference` with random reaches, on a river tree with side
  pots and wide ranges: within 1e-6 of the largest value.
- Solves:
  - the tiny 3-way river and turn of `tests/correctness.rs`, river_srp3 and turn_srp3;
  - gains and EVs against the CPU after the same iterations;
  - f32 and low_memory, with and without nodelocking.
- One leaf-net label spot end to end: class deltas against the CPU label within label noise.

## Tuning (part of done)

1. **Profile** the first correct version: per-pass GPU times (reach, decisions, each terminal kind, chance sums,
   values) with separate command buffers, as the GPU speed agent did heads-up (`gpu_bench`'s profile), plus host time
   and syncs.
2. **Tune** in order of the profile:
   - memory layout (hands of a terminal contiguous per player; strength orders and per-card tables packed per river);
   - threadgroup sizes per terminal kind;
   - fused passes (terminal + parent value, `up_rm`-style fused regret match);
   - fewer syncs (several iterations per command buffer);
   - occupancy against the threadgroup memory used.

   Each change is kept only if it is measurably faster with unchanged results.
3. **Measure** against the tuned CPU engine from theta-3way-speed (after it lands) per tree class: river, turn, flop;
   narrow and wide ranges; the label tree. Compare against one CPU thread (data) and 11 threads (app).
4. **Route**: `auto` and `theta tune` send a 3-way class to the GPU only where the tuned GPU measured faster.
   Elsewhere the CPU runs, with the reason in `run.device_note`.

## Order and rough effort (estimates)

| step | estimate |
|---|---|
| Metal host plan for 3 players, decisions, chance; river chip EV terminals; terminal tests | 1-1.5 days |
| turn / flop trees, the label tree end to end, solve tests | 0.5 day |
| profile + tune (Metal), CPU comparison per class, router classes | 1-1.5 days |
| CubeCL port + tuning + NVIDIA check | 1-1.5 days |
| 16-bit rows on the GPU | 0.5 day |
| ICM / bounties / FGS terminals (phase 2) | 1-2 days |

Open question for the coordinator: a GPU worker in the leafnet3 generator beside the CPU workers. That touches
`theta-api/examples/leafnet3_data.rs`, the leaf-net agent's file.
