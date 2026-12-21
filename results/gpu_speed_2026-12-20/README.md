# GPU speed-ups without accuracy loss (2026-12-20)

Kevin approved 2026-12-20 ("can we do 1,2,3,4"), items 1 and 2 of the speed list:

1. **GPU rivers and turns on the breadth-first kernel.** Since the prefix-sum showdowns (`term_ps`) and GPU suit
   symmetry (results/gtopen_port_2026-12-20) the breadth-first Metal kernel beat the subtree kernel that `device: "gpu"`
   ran for rivers and turns (river_srp 0.097 vs 0.156 ms, turn_srp 1.98 vs 2.97 ms per iteration). Route each spot to
   the faster kernel, measured on a spread of rivers and turns; keep the subtree kernel where it is faster or the only
   one that fits memory.
2. **The idle GPU for leaf-net training data** (branch theta-gpu-leafnet, on theta-datagen-fast): LEAFNET_DEVICE=gpu in
   `leafnet_data` and an opt-in GPU worker in mac_data.sh; `leafnet/` here.

**Ante structure**: the postflop cases (item 1) have no ante: every spot starts postflop with the pot as dead money
(1000 chips). The leaf-net spots (item 2) post a BB ante of 1bb first, from the stack (blinds 0.5 / 1, in position on
the button, out of position in the big blind), pot 10bb at the flop.

## Item 1: the router (branch theta-gpu-speed)

`theta_postflop::gpu_kernel::GpuRun::start`:

- `subtree_slower` now names turns and river trees of 64 nodes or more too (besides flops and ranges under 64 hands):
  the breadth-first kernel runs them in f32, low_memory and compact storage (measured below).
- **Memory check.** `breadth_first_bytes(game)` counts what the breadth-first kernel would hold beyond the game's rows,
  from the tree as built (12 bytes per entry for the current strategy and copies where the arenas cannot be lent, a
  value row of the larger range and a reach row of both per node, 64 bytes of node tables per node, the prefix-sum
  layouts). When that is over half the available memory (`theta_runtime::sysinfo::available_memory`), the subtree
  kernel runs instead (about 16x less working memory), and `run.gpu_kernel_note` says so ("subtree GPU kernel: the
  breadth-first kernel would need about N MB of working rows, over M MB"). `GpuRun::start_with_budget` takes the
  budget explicitly (tests). The study layer's memory check before a GPU solve already counted the breadth-first
  kernel's rows (`estimate::gpu_working_bytes`), so no solve it lets through gets bigger.
- Exact bunching stays breadth-first (the subtree kernel does not take it); the CPU+GPU split (device both) still runs
  the subtree kernel; wgpu (Linux, Windows) is unchanged (subtree only).
- `gpu_bench`: `BOARD=`, `MENU=big` (river_big's menu on any spot), `RANGES=wide` (every hand); the board is printed at
  the end of the result line (older summary scripts' regexes still match).

### Measurements (2026-12-21 00:50, quiet machine, bench lock)

`timings.sh` under `scripts/bench.sh lock --quiet` (load 2.8 at the start, the leaf-net workers paused), `summary.py`
-> `summary.md` (every case; raw/timings.txt): breadth-first vs subtree, ms per iteration, medians of 3 processes
alternating, ISO=1 (the reduced tree, as postflop_solve builds it for the GPU). Spread: rivers Kh7d2c5s9h (rainbow),
Kh9h5d2d7c (two-tone), Kh9h5h2c7d (monotone flop), 7c7dAh2s9h (paired); turns Kh7d2c5s, Kh9h5d2d, Kh9h5h2c, 7c7dAh2s;
small menu (33 / 75 % + all-in, cap 2: a 33-node river tree) and big menu (25-150 % + all-in, raises 50 / 100 % +
all-in, cap 3: 141 nodes); f32, low_memory, compact; plus every hand for both on the rainbow river and turn, and ICM
50/30/20 on a river and a turn. BB defend vs BTN open, stack 2000, pot 1000 chips. Subtree / breadth-first time
(above 1: breadth-first faster):

| class | f32 | low_memory | compact | breadth-first MB vs subtree MB |
|---|---|---|---|---|
| turn, big menu (4 boards) | 1.65-1.73x | 1.67-1.73x | 1.93-2.08x | 129-180 vs 3.6-5.3 |
| turn, small menu (4 boards; ICM 1.51x) | 1.51-1.63x | 1.45-1.60x | 1.49-1.66x | 21-30 vs 1.5-1.8 |
| turn, every hand | 1.04x | 1.01x | 1.18x | 86 vs 4.5 |
| river, big menu, 141 nodes (4 boards) | 1.14-1.28x | 1.15-1.28x | 1.00-1.19x | 0.5-0.6 vs 0.09 |
| river, small menu, 33 nodes (4 boards; ICM 0.79x) | 0.77-0.91x | 0.75-0.97x | 0.68-0.71x | 0.2 vs 0.08 |
| river, small menu, every hand | 1.04x | 1.05x | 0.78x | 0.5 vs 0.22 |

Answers (summary.md's last column, mean gain in % of the pot after the run's iterations): in f32 equal to 4 digits on
most cases and at most 0.07 % of the pot apart otherwise (float order); in low_memory and compact the last iterate
oscillates, so single snapshots differ more (up to several % of the pot on a turn after 100 iterations), in both
directions; the differential tests (correctness below) bound each kernel against the CPU.

**Routing, final:** turns and flops on the breadth-first kernel; rivers by tree size, `MIN_BREADTH_FIRST_RIVER_NODES`
= 64 (between the 33-node trees the subtree kernel wins, 0.68-0.97x, and the 141-node ones breadth-first wins,
1.0-1.28x); river trees below that on the subtree kernel (the every-hand small river: 0.96x in f32 and low_memory,
1.28x faster in compact). The memory check comes on top. Tests: the routing test now uses a big-menu river for the
breadth-first cases and checks a small river goes to the subtree kernel with no note; theta-api's `agree` expects
the subtree kernel on its small river, breadth-first on its turn.

### Correctness

| test | result |
|---|---|
| `gpu_kernel::tests::routes_to_the_faster_kernel_and_falls_back_with_the_reason` (a 64+-node river breadth-first and, with no memory budget, subtree: both within 0.2 % of the pot of the CPU's exploitability after 60 iterations, the GPU suite's tolerance; the exact budget boundary; a small river on the subtree kernel; turn; small range; exact bunching; separable refusal; flop; compact both ways) | pass |
| `gpu_kernel::tests::breadth_first_bytes_bound_the_kernel` (estimate >= `GpuSolver::bytes` and <= 3x it: f32, isomorphic, low_memory, compact; river, rainbow turn, two-tone turn) | pass |
| theta-postflop `--features gpu --lib`, every test with gpu in its name (25) | pass |
| theta-api `--features gpu` `tests/gpu.rs` + `tests/device.rs` (16; gpu.rs now expects `breadth_first` on rivers, turns, low_memory and compact, within the same bars as before) | pass |

**A void run.** A first run of theta-api's GPU tests (20:30) linked a theta-postflop built from another checkout: two
worktrees shared one `CARGO_TARGET_DIR`, cargo names a workspace crate's artifacts by its path relative to the workspace
root, and its freshness check looks only at the mtimes of the files the last build read, so the other checkout's
library counted as fresh. That run's 3 failures (`gpu_kernel` "subtree") are void; after `cargo clean -p` of the
changed crates the suite passes (above). The leaf-net branch builds in its own target folder since.

## Item 6: the breadth-first kernel itself

Instruments first, changes only where the morning A/B (`item6.sh`, `item6_summary.py` → raw/item6.txt) shows a gain
with the same answers:

- **Per-phase profile** (`GpuSolver::set_profile`, gpu_bench `GPU_PROFILE=1`): each phase of an iteration (reaches,
  terminals, values with the DCFR update) in a command buffer of its own, timed by the GPU's own clock
  (`GPUStartTime` / `GPUEndTime`). Indicative only (loaded machine, fast-test build), turn Kh7d2c5s small menu:
  reaches 0.64, terminals 0.59, values 0.95 ms per iteration: the level passes, not the showdowns, take ~70 %.
- **Threadgroup width** along the hands (`set_threadgroup_width`, `GPU_TGW`; 64 by default): 32 / 64 / 128 / 256.
  Same gain and EVs at every width (it only regroups independent threads).
- **Regret matching fused into the values pass** (`up_rm`, `set_fused_regret_matching`, `GPU_FUSE=1`): the traverser's
  new strategy is written where its regrets are updated, so the next pass skips its `rm` dispatches (one per decision
  level). Same arithmetic on the same entries by the same thread: the same bits
  (`gpu::tests::fused_regret_matching_gives_the_same_bits`: river, turn and a reduced two-tone turn, fused from the
  start and half-way). DCFR with sums only; low_memory / compact keep `rm_li`. Off until the A/B.
- **Router fallback**: where the breadth-first kernel is preferred but its `new` refuses the game, the subtree kernel
  takes it when it can (with the reason in the note).

Not done: f16 rows (the GPU differential tests' tolerances are tighter than f16's 11 bits over 1,000 iterations; not
tried), batching CPU↔GPU syncs (the loop already encodes all iterations of a call in one command buffer; the only
syncs are at `iterate`'s end).

River_polar and CubeCL (2026-12-20 22:20, results/gpu_cubecl_2026-12-20/raw/mac_cache.jsonl): CubeCL's WGSL-style path
(plane 0) ran 0.044-0.049 ms/iteration vs 0.125 for the Metal subtree kernel, with the same bits in f32. The router
puts that spot (9 / 5 hands) on the breadth-first kernel (0.055, results/gpu_subtree_2026-12-18), so the gap is
1.1-1.2x, launch-bound on a two-node tree, and the CPU (0.0012) is 40x faster than either: nothing to port.
