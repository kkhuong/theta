# The subtree kernel's first support: the compact storage's 8-bit rows (2026-12-19, slot a)

Kevin (2026-12-19, "build the right supports"): the subtree kernel should take what still falls back to the
breadth-first `GpuSolver`, one support per branch, compact storage first. Branch theta-gpu-subtree-compact2, on top of
theta-gpu-subtree-plan, where the Metal kernel builds from `subtree_plan::Plan` (the host side shared with slot b's
wgpu kernel). **Ante structure**: none; every spot starts postflop, with the pot as dead money at the root (1000
chips).

## What it does

- **Plan (shared host side).** `subtree_plan::prepare_rows8(game, rows8)` accepts the compact storage for a backend
  that reads 8-bit rows. It builds the shared river subtrees (lever 2) for good (`Game::unshare_rivers`), as the
  breadth-first kernel does. `PlanOptions { rows8, fp8_arena_offsets }` controls the new tables:
  - `GNode::kp` bit `R8` on an 8-bit decision: `roff` is its first 16-bit word, `aux` its row index.
  - `Plan::sc8`: each row's scale.
  - `Plan::lo8` / `lt8`: the trimmed rows' tables (lever 1, the river rows without the hands the board blocks). Per
    `Live`: the kept count, each hand's kept index, the kept hands.
  - `Plan::act_r8`, `fp8_len`.

  The wgpu kernel passes `rows8: false`, so it keeps refusing compact until its shader reads these tables. **For slot
  b**: the tables and the encoder's steps below are what a CUDA / HIP / WGSL port reads.
- **Metal kernel.**
  - Regret matching decodes the codes (`code8`, `dec8`). A left-out hand has regret 0, so it plays uniform, as the CPU
    decodes it.
  - On the way out of an 8-bit decision of the traverser, each thread computes its hands' new DCFR+ regrets in
    registers. The threadgroup then encodes the row as `fp8::encode_words` does:
    1. the row's maximum over the kept hands (one reduction barrier);
    2. the scale, and the seed from the row's first and last entries (broadcast in the same barrier);
    3. stochastic rounding (`enc8`, `bits8`);
    4. the per-hand guard: a thread holds all of a hand's actions, so the guard is its own;
    5. each code written as one byte (entry e is byte e of the word array).
  - The 8-bit primitives are now one Metal source shared with the breadth-first kernels (`gpu::FP8_METAL`), compiled
    with fast math off. The encoder's bit-exactness test (`gpu_encoder_matches_the_cpu_bit_for_bit`) covers them.
  - The node table, threadgroup memory (reductions 2 x 40 floats) and dispatches are otherwise unchanged.
- **Routing** (`gpu_kernel`): compact games go to the subtree kernel. `subtree_refusal` is now `subtree_unsupported`
  (16-bit, bunching, locks) or `subtree_slower`. `subtree_slower` covers ranges under 64 hands and, new, **flop
  trees**, measured below. The CPU+GPU split checks only `subtree_unsupported`, since it walks the top tree on the CPU.
  It still refuses compact: its CPU top walk reads f32 rows; that is the next step.

## Correctness

`cargo test --release -p theta-postflop --features gpu --lib gpu_subtree`:

| test | what | result |
|---|---|---|
| `subtree_compact_matches_the_cpu_kernel` | 200 iterations of DCFR+, river Ks7d2c5h9s and turn Ks7d2c5h, every set of levers (off, share, trim, on); the breadth-first kernel's bars (exploitability, EVs within the two exploitabilities, action frequencies against the CPU's own rounding noise: weights times 1 + 2^-20) | closer to the CPU than the CPU's rounding twin. River: exploitability CPU 0.0917, twin 0.0961, subtree 0.0970 % of the pot; frequencies 0.127 points vs the twin's 0.299. Turn: 0.1505 / 0.1545 / 0.1573, frequencies 0.037 vs 0.050 (trim on: 0.020 vs 0.021) |
| `subtree_compact_is_bit_identical_across_cuts_and_runs` | race detector for the byte writes and the scale: 1 / 4 / 48 units, arenas and copies, river 40 and turn 8 iterations | identical words and scales |

`gpu_kernel::tests::routes_to_the_subtree_kernel_and_falls_back_with_the_reason` now also checks a flop (breadth-first,
"a flop tree") and a compact river (subtree). theta-api's `tests/gpu.rs` expects `run.gpu_kernel` "subtree" for
compact.

## Measurements

Gate harness `../gpu_subtree_2026-12-18/bench.sh` (medians of 3 processes; CPU and breadth-first in one process,
subtree alone in another, the order alternating; 11 CPU threads), under `scripts/bench.sh lock --quiet` (load under 3
at the start, `BENCH_ANYTIME=1`, by day: 5-minute averages 6-13 before). Swap was steady at 3.76-3.77 GB. ms per
iteration:

| spot | storage | nodes / terminals | units (top, largest) | CPU | breadth-first | subtree | vs CPU | vs breadth-first |
|---|---|---|---|---|---|---|---|---|
| river (river_srp) | compact | 33 / 21 | 7 (2, 4) | 0.106 | 0.160 | **0.074** | 1.43x | 2.16x |
| river_big | compact | 141 / 93 | 15 (2, 12) | 0.431 | 0.286 | **0.173** | 2.50x | 1.66x |
| turn | compact | 7089 / 4570 | 250 (11, 49) | 4.577 | 4.142 | **3.344** | 1.37x | 1.24x |
| flop (small) | compact | 191844 / 106136 | 21464 (1036, 5) | **68.50** | 91.71 | 146.08 | 0.47x | 0.63x |
| river | low_memory | 33 / 21 | 7 (2, 4) | 0.077 | 0.133 | 0.068 | 1.14x | 1.96x |
| turn | low_memory | 7089 / 4570 | 250 (11, 49) | 3.125 | 3.847 | 2.991 | 1.04x | 1.29x |
| flop (small) | f32 | 191844 / 106136 | 21464 (1036, 5) | **42.86** | 90.55 | 136.98 | 0.31x | 0.66x |
| flop (small) | low_memory | same | same | **46.45** | 88.94 | 140.63 | 0.33x | 0.63x |
| flop (small) | f32, ICM | same | same | **39.58** | 88.51 | 132.85 | 0.30x | 0.67x |

(`run1/`, `flop/`: runs, summaries, meta.)

- **Compact rivers and turns: the subtree kernel is the fastest GPU path**, and it beats this Mac's CPU, which pays
  for decoding and encoding the 8-bit rows: river 1.43x, river_big 2.50x, turn 1.37x. This is the first class where a
  GPU kernel beats the CPU on chip EV here. `auto` stays as theta tune measures it: tune's `chipev-compact` classes now
  run the subtree kernel when it measures device "gpu".
- **Flops: the subtree kernel alone is 0.63-0.67x the breadth-first kernel in every storage.** Its top tree (1036 top
  nodes) is walked by one threadgroup. The merged routing (main 11e7296) sent f32 flops to it, so `device: "gpu"` on a
  flop was slower than before; `subtree_slower` now sends them back. (`auto` never chose the GPU for a chip-EV flop on
  this Mac; exact bunching was always breadth-first.) The CPU+GPU split is not affected: it walks the top tree on the
  CPU.

**A cost found afterwards and fixed** (merge/README.md in ../gpu_subtree_2026-12-18): the 8-bit path in the hot
loops slowed f32 and low_memory trees about 10 %. The host now compiles it only for trees with 8-bit rows (`R8ROWS`),
and f32 and low_memory are back within 1-3 % of the merged kernel, with the same bits. The compact rows above use the
8-bit path, unchanged.

## Next

- The split with compact rows (the CPU top walk and units read 8-bit rows: `walk_last_iterate` does already).
- The flop's top walk on the GPU: parallel over the top tree's own levels, or deeper units; then flops can come back
  to the subtree kernel.
- Shared rivers natively (lever 2 without unsharing), then locks, 16-bit, exact bunching, small ranges, in that order.
