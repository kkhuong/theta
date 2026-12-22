# Subtree kernel merged as the `device: "gpu"` kernel (2026-12-19, slot a, branch theta-gpu-subtree-merge)

The owner approved merging the subtree-major kernel (../README.md) as theta's `device: "gpu"` kernel, keeping `auto` as
measured. **Ante structure**: none; every spot starts postflop, the pot dead money at the root (1000 chips; river_polar
100).

## What changed against the Dec 18 patch

- `gpu_subtree.patch` applied cleanly onto main 9bf84f6. One API change on main: `ChanceNode::children` is private now
  (the accessor panics on shared river subtrees), so the kernel's flattening uses `children()` / `children_mut()`.
- **Shared river subtrees (lever 2) and trimmed rows (lever 1)** exist only in the compact storage, which the subtree
  kernel refuses before it flattens anything (`is_compact()`), so it never meets them; the comment in `build` says so.
  Those trees go to the breadth-first kernel, which unshares them (`Game::unshare_rivers`) as before. Native support
  is the follow-up "compact 8-bit rows / shared rivers" (decided 2026-12-19).
- The probe knobs of the Dec 18 work were removed from the engine (env reads `THETA_GPU_SUBTREE_NB`, `_NCAP`, `_UNITS`,
  `_REPS`, `_XB`, `_DUP` and their shader `#ifdef`s); the defaults they overrode are unchanged. A fixed unit target
  is `SubtreeSolver::with_options(game, share, Some(n))` (gpu_bench: `GPU_SUBTREE_UNITS=n`).
- **Routing**: new module `theta_postflop::gpu_kernel` (`GpuRun`), host-side only so the CUDA / HIP port (slot b,
  branch theta-gpu-xplat) can route the same way. `GpuRun::start(&mut game)`:
  1. `subtree_refusal(game)`: 16-bit storage, compact storage, any bunching, locks / trust-the-read, or fewer than
     `MIN_SUBTREE_HANDS` = 64 hands in the larger range: the reason; else `SubtreeSolver::new`, and if that refuses
     (a threadgroup that would not fit), its reason;
  2. with a reason: `GpuSolver::new` (breadth-first), the note `breadth-first GPU kernel: <reason>`;
  3. neither: the error gives both reasons (`the GPU has exact bunching only ... (subtree kernel: bunching ...)`).
  Same interface as both kernels: `iterate`, `sync_strategy_sums`, `write_back`, `finish`, `bytes`, `is_shared`,
  `is_last_iterate`, plus `kernel()` (`Kernel::Subtree` / `BreadthFirst`, `.name()` "subtree" / "breadth_first") and
  `note()`.
- theta-study's `Engine::gpu_start` returns a `GpuRun`; `postflop_solve`'s `run` gets `gpu_kernel` and, on the
  fallback, `gpu_kernel_note` (only when the run was on the GPU, so CPU answers and the goldens are unchanged).
  theta-check's `THETA_CHECK_GPU=1` uses `GpuRun` and prints the kernel.
- `theta tune` measures `device: "gpu"`, so it now measures the routed kernel per class (unchanged code: tune.rs
  belongs to slot c's device-both work). On this Mac no class but exact bunching (breadth-first) goes to the GPU, as before; a bigger Apple GPU
  picks the subtree kernel where it measures faster. `auto`'s built-in rule (no measurement) is unchanged.

## Tests (all on main + this branch)

`cargo test --profile fast-test -p theta-postflop --features gpu --lib gpu`: the four subtree tests of ../README.md
(CPU agreement, bit-identical across cuts and runs, ICM, low_memory), every breadth-first test, and the new
`gpu_kernel::tests::routes_to_the_subtree_kernel_and_falls_back_with_the_reason` (wide ranges -> subtree, agrees with
the CPU; KK,65s vs QQ -> breadth-first "under 64"; exact bunching -> breadth-first "bunching"; separable bunching ->
error with both reasons). `cargo test -p theta-api --features gpu --test gpu`: now also asserts `run.gpu_kernel`
(subtree on f32 river / turn and low_memory; breadth_first with the reason for exact bunching and compact), and
`settled_root`, `tuning` with the feature.

## Re-measured gate table

`run.sh` (the same cases, iterations and harness as ../gate1: medians of 3 processes, CPU and breadth-first in one
process, subtree alone in another, order alternating; 11 CPU threads), release build of this branch's gpu_bench,
under `scripts/bench.sh lock --quiet` (load under 3).

**By day** (`day/`, 14:04, `BENCH_ANYTIME=1`, load 2.65 -> 2.22, swap steady 3.91 GB; the desktop session active,
WindowServer ~40 % CPU), ms per iteration:

| spot | payoff | storage | CPU | breadth-first | subtree | vs CPU | vs breadth-first | Dec 18 subtree (night) |
|---|---|---|---|---|---|---|---|---|
| river_polar | chip EV | f32 | 0.0012 | 0.0562 | 0.1376 | 0.01x | 0.41x | 0.1264 |
| river (river_srp) | chip EV | f32 | 0.0617 | 0.1359 | 0.0711 | 0.87x | 1.91x | 0.0614 |
| river_big | chip EV | f32 | 0.2658 | 0.2430 | 0.1570 | 1.69x | 1.55x | 0.1423 |
| river_wide | chip EV | f32 | 0.2027 | 0.3190 | 0.1128 | 1.80x | 2.83x | 0.1040 |
| turn | chip EV | f32 | 2.3943 | 3.9561 | 2.9848 | 0.80x | 1.33x | 2.9737 |
| river | ICM | f32 | 0.0654 | 0.1238 | 0.0741 | 0.88x | 1.67x | 0.0618 |
| turn | ICM | f32 | 2.3127 | 4.0489 | 2.9530 | 0.78x | 1.37x | 2.9384 |
| river | chip EV | low_memory | 0.0651 | 0.1245 | 0.0715 | 0.91x | 1.74x | 0.0588 |
| turn | chip EV | low_memory | 2.5365 | 3.8860 | 2.6845 | 0.94x | 1.45x | 2.7328 |

Turns match Dec 18 within 1 %. The latency-bound rivers read 8-21 % slower on the subtree kernel, and the unchanged
breadth-first kernel 2-7 % slower on river_polar / river_srp. The kernel itself is the Dec 18 one: the same cut
(river 7 units under 2 top nodes, river_big 15 under 2), the same working bytes (60 / 78 KB, arenas shared) and
bit-identical answers (OOP EV 378.6589 / 377.8926 in both runs). So this is read as GPU contention by day (the
display), not a regression. The night-window re-run is below when taken.

Agreement after the same iterations (`day/summary.md`, last block): mean gain and OOP EV as on Dec 18, e.g. river_big
0.0417 % pot, EV 377.8926 on all three; turn 2.3200 (CPU) / 2.3184 (breadth-first) / 2.3197 (subtree).

**Quiet** (`quiet/`, 18:19, load 2.07, `BENCH_ANYTIME=1`; binary of theta-gpu-both-compact before its R8ROWS fix):
the rivers came out 8-30 % slower than on Dec 18 again. An A/B in one quiet window (18:20-18:30, 3 alternating
repeats each, `GPU_SUBTREE=1 ONLY=gpu`, ms per iteration) separated the causes:

| spot | merged kernel (11e7296) | + 8-bit rows, before R8ROWS | + R8ROWS (d13fb26) | Dec 18 (night) |
|---|---|---|---|---|
| river (river_srp) f32 | 0.066-0.068 | 0.069-0.070 | 0.065 | 0.0614 |
| river_big f32 | 0.147-0.150 | 0.161-0.165 | 0.152 | 0.1423 |
| turn f32 | 3.00-3.05 | 3.33-3.34 | 3.07-3.09 | 2.9737 |
| turn low_memory | 2.69-2.77 | 3.06-3.07 | 2.69 | 2.7328 |

- **The merged kernel is within 3-8 % of Dec 18** (turn 2-3 %, rivers within run-to-run noise of a 60 us pass). No
  regression from the port. The first river run of a window is slower (0.085 ms, a cold GPU clock), which is why
  single by-day runs read high.
- **The 8-bit support cost f32 and low_memory about 10 %**: a per-entry branch and index table in the hot loops.
  Fixed in d13fb26: the host compiles the 8-bit path only for a tree that has 8-bit rows (`R8ROWS`). Since then f32
  and low_memory are back within 1-3 % of the merged kernel, with the same answers (OOP EV 378.6589, 377.8926,
  312.2883, 314.2680 in all three builds).

## Files

- `run.sh`: the re-measure (wraps ../bench.sh with the gate1 cases).
- `day/`: the day run (`runs.txt`, `summary.md`, `meta.txt`, `swap.log`).
- `quiet/`: the quiet run (same files).
