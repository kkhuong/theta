# CPU and GPU on one solve: device "both" (2026-12-19, slot a, branch theta-gpu-both-engine)

Kevin (2026-12-19): a `both` device, with the CPU and the GPU working on the same solve, and `auto` (via theta tune)
choosing CPU, GPU or both per machine and spot class. This folder is the engine side (theta-postflop
`gpu_split::SplitRun`, theta-study `Engine::both_*`). Slot c owns the `device` plumbing, tune's three-way choice and
batch-level both (branch theta-device-both). **Ante structure**: none; every spot starts postflop, with the pot as dead
money at the root (1000 chips).

## Design

Each pass (one iteration, one traverser):
1. The GPU walks its share of the subtree kernel's units (`gpu_subtree`: river subtrees under the turn; turn and river
   subtrees under the flop). This is one dispatch over the first units of a permuted dispatch order.
2. At the same time, the CPU walks the other units with its own kernel, in place over the same rows: the GPU's buffers
   wrap the game's arenas (unified memory, no copies). The kernel is `fast::walk`, or the last-iterate walk for
   low_memory.
3. After the GPU's pass, the CPU walks the top tree. The unit roots are leaves: the GPU's rows are read straight from
   its value buffer, the CPU's are kept in memory.

Units are disjoint, so the two sides never write the same row. The top nodes are read by both and written only by the
top walk, which runs after both sides are done. There is one GPU round trip per pass.

The interface for slot c (and for slot b's CUDA / HIP port):
- `SplitRun::new(&mut Game, gpu_share: Option<f32>, cpu_threads: usize)`, then `iterate(&mut Game, n)`,
  `sync_strategy_sums`, `write_back`, `finish`.
- Reports: `share()`, `note()`, `units()`, `phase_ms()` (per pass: the CPU's units, the wait for the GPU, the top walk).
- `split_refusal(&Game)` checks without building.
- GPU-side hooks on `SubtreeSolver` (crate-internal, host-side only): `split_units`, `split_tree`, `set_unit_order`,
  `split_units_start`, `split_wait`, `value_slots`, `set_iteration`.

**Share.** `gpu_share` is the GPU's fraction of the units' terminal work. Units are dealt largest first, each to the
side with the lower load per share (deterministic). A fixed share gives the same bits every run. `None` calibrates:
- Iteration 1 runs half and half, as a warm-up.
- Iterations 2-8 bisect the share over 0.05-0.95. After the CPU has walked its units, does it still wait for the GPU
  (more than 0.1 ms or 5 % of the CPU's time, in either pass)? If so the share goes down, otherwise up.
- From iteration 9 the share is fixed.

How the calibration got here (all measured below):
1. A throughput model, timing each side alone, under-rated the GPU. The two sides share memory bandwidth, and the
   CPU's units are the critical path.
2. Timing whole iterations at five shares picked too low a share: the work per iteration changes early in a solve.
3. The command buffer's `status()` lags the GPU's end by a few hundred microseconds, so it is not the signal.

The third version is within 2-11 % of the best fixed share in low_memory, and up to 11 % off in f32 on the flop. For
`auto`, theta tune can measure fixed shares (slot c) instead.

**Refused, with the reason:**
- no Metal device;
- what the subtree kernel refuses: exact bunching, locks, 16-bit storage, and for now the compact storage (to join
  once the subtree kernel has 8-bit rows);
- one unit only;
- rows the GPU had to copy (a tree under one 16 KB page).

## Correctness (the safety layer)

`cargo test --release -p theta-postflop --features gpu --lib gpu_split`, on a turn (Ks7d2c5h, 50 % bets, 100 %
raises, all-in, cap 2, rake 5 % cap 3, pot 100, stack 150):

| test | what | result |
|---|---|---|
| `split_matches_the_cpu_kernel_row_by_row` | every regret and sum row after 1 and 2 iterations, shares 0.25 / 0.5 / 0.75, f32 and low_memory, against the CPU kernel | the largest gap is no more than the subtree kernel's own against the CPU (7.96e-7 at 1 iteration, 3.8-5.1e-6 at 2) |
| `split_is_bit_identical_across_runs` | race detector: fixed shares 0.3 / 0.6, 12 iterations, 1 / 4 / 4 CPU threads, f32 and low_memory | identical bits |
| `split_converges_like_the_cpu_kernel` | f32 120 iterations (shares 0.25 / 0.75 / calibrated), low_memory 1000 (0.25 / 0.75); the CPU's own rounding noise (weights times 1 + 2^-20) as the yardstick | e.g. f32 CPU 0.164, split 0.163-0.171 % of the pot (rounding noise 0.014); low_memory CPU 0.037, split 0.033 / 0.047 |
| `split_refusals` | an out-of-range share; a river under one page | refused with the reason |

What was checked on the way:
- **From iteration 3 the solves take different rounding paths.** One exact tie in one kernel's sums is broken by an
  ulp in the other's; a single entry of this turn then differs by 0.26 between the subtree kernel alone and the CPU.
  So the long run is compared against the CPU's own rounding noise, not entry by entry.
- **The split is its own rounding path.** CPU units sum terminals in f64, GPU units in f32. Its last iterate wanders
  as much as the CPU's and the GPU's do from each other. In low_memory over 2000 iterations, the split runs at seven
  shares ended at 0.023-0.037 % of the pot against the CPU's 0.021 (and its rounding twin's 0.022). This is
  deterministic for a fixed share, and in the first iterations every row agrees as above, so it is path noise, not a
  wrong update. f32 with sums is smooth (1000 iterations: all within 0.0031-0.0035).
- A first version walked the top tree on the GPU: its serial threadgroup cost 0.5-1.1 ms a pass on the turn. A second
  version walked it on the CPU sequentially, cloning each unit's reaches: 33-42 ms a pass on the flop (21,464 units).
  The top walk now runs on the CPU in parallel: turn 0.15 ms, flop 3.4 ms a pass.

## Measurements

`bench.sh` runs gpu_bench's turn and flop spots:
- turn: Kh7d2c5s, BB defend (416 combos) vs BTN open, stack 2000, 33 / 75 % + all-in, cap 2;
- flop: Kh7d2c, one 75 % bet per street, no raises, stack 3500.

Each case is run in f32 (DCFR with sums) and low_memory (DCFR+ last iterate). Each mode runs in its own process, the
order rotating; the figure is the median of 3 processes, in ms per iteration. Warm-up iterations are excluded (and in
"both", the calibration).
- CPU: 11 threads.
- GPU: the subtree kernel alone.
- both: calibrated.
- split-X: a fixed share X.

The runs were under `scripts/bench.sh lock --quiet` (load under 3 at the start; `BENCH_ANYTIME=1`, by day: the
machine had been loaded, with 5-minute averages of 6-15, so expect a few % of noise). Swap was steady at 3.78 GB.

**Final (`run5/`, 16:22, the calibration above):**

| case | CPU | GPU (subtree) | both (calibrated) | split-0.3 | split-0.5 | split-0.7 | both vs best single |
|---|---|---|---|---|---|---|---|
| turn f32 | 2.117 | 3.194 | 2.001 | **1.979** | 2.108 | 2.728 | 1.06x |
| turn low_memory | 2.411 | 3.027 | 1.919 | 2.120 | **1.848** | 2.381 | **1.26x** |
| flop f32 | 43.87 | 125.39 | 46.95 | **42.30** | 47.24 | 61.35 | 0.93x (split-0.3: 1.04x) |
| flop low_memory | 50.03 | 116.18 | 45.28 | 49.05 | **42.91** | 55.68 | 1.10x (split-0.5: 1.17x) |

The calibrated shares were: turn f32 0.15-0.38, turn low_memory 0.37-0.45, flop f32 0.38, flop low_memory 0.44-0.49.

**On this Mac (M3 Pro, 14-core GPU):**
- "both" helps in low_memory: 1.10-1.26x over the CPU, and up to 1.17x at the best fixed share.
- In f32 it ties: turn 1.06x, flop 0.93-1.04x depending on the share.
- The GPU alone is 1.5x (turn) to 2.9x (flop) slower than the CPU here.
- Phases per pass (both, calibrated): the CPU's units take most of the time. Turn: CPU units 0.8 ms, GPU wait about
  0.05 ms, top walk 0.15 ms. Flop: 16 ms, 1-2 ms, 3.4 ms. The CPU slows when the GPU runs beside it (shared memory
  bandwidth): 60 % of the flop's units take 74 % of its whole CPU pass.

So `auto` should take "both" only where theta tune measures it faster, which on this machine means low_memory turns
and flops. Bigger Apple GPUs (Max, Ultra) should gain more.

Earlier runs, kept for the record, each with its design:
- `run1/`: GPU top walk, throughput calibration. Turn 0.85-0.97x, flop 0.38-0.50x.
- `run2/`: CPU top walk in parallel, throughput calibration.
- `run3/`: five-share timing.
- `run4/`: status-based bisection.

## Compact storage in the split (branch theta-gpu-both-compact, after the subtree kernel's 8-bit rows)

- **The CPU's walks read and write 8-bit rows.** The units use the CPU kernel's last-iterate walk, which handles them
  already. The top walk decodes an 8-bit top row (a river decision above the units), updates it and encodes it again
  with `Packed::store_regrets`, as the CPU kernel does.
- **Who has which scale.** A row's 8-bit scale lives in its node for the CPU and in the GPU's scale buffer for the
  GPU. `SplitRun` keeps a per-node mask of the rows the CPU updates (the top tree and its units). The write-back
  (`SubtreeSolver::write_back_keeping`) leaves those rows as the game has them. A calibration re-split first writes the
  GPU's rows back, then loads every row into the GPU's buffers (`load_from_game`). The GPU's path strategies through a
  CPU-updated 8-bit top row are unaffected by its stale scale, since a row's scale cancels in regret matching.
- **Copied rows.** Where an arena is under one 16 KB page (the compact turn's f32 rows: its turn decisions alone), the
  GPU's rows are copies. The split now keeps them in step: the top tree's rows go into the GPU's copies after each top
  walk, and every row at a re-split. It no longer refuses such trees.

Tests:
- `split_matches_the_cpu_kernel_row_by_row` and `split_is_bit_identical_across_runs` now include compact (both levers
  on). The gap to the CPU after 1 / 2 iterations is 3.3e-2 / 6.7e-2, the same as the subtree kernel alone; that is the
  8-bit rounding.
- `split_converges_like_the_cpu_kernel` includes compact at 1000 iterations, fixed shares and calibrated. Compact's
  last iterate spikes on every kernel: the CPU's own solve reaches 0.75 % of the pot at iteration 1200, between 0.17
  and 0.21. So the last-iterate modes compare the best of the checks at 800 / 900 / 1000, as the spike guard reads
  several checks. Compact: CPU 0.170, split 0.182 / 0.182 / 0.204 (calibrated).
- `split_refusals`: a small river with copied rows runs and agrees with the CPU; exact bunching is refused.

Measured (`compact/`, 18:18, quiet: load 2.06; the same harness and spots, `storage: "compact"`):

| case | CPU | GPU (subtree) | both (calibrated) | split-0.3 | split-0.5 | both vs best single |
|---|---|---|---|---|---|---|
| turn compact | 3.239 | 3.395 | 2.411 | 2.781 | **2.298** | **1.34x** (split-0.5: 1.41x) |
| flop compact | 65.03 | 148.66 | **57.77** | 59.87 | 58.93 | **1.13x** |

The calibrated shares were 0.42-0.46 (turn) and 0.44 (flop). Compact gains the most from both: the CPU pays for 8-bit
decoding and encoding, so the GPU's share of the work is worth more.

## Not done

- Pipelining the passes with a shared event: the next pass's GPU units start right after this pass's top walk, so the
  round trip is already one per pass; not needed at these sizes.
- The CPU side's units could be walked with less overhead (60 % of the work at 74 % of the time). That is part of the
  memory-bandwidth contention, not measured apart.
