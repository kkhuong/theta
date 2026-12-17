# GTOpen improvements, second batch (2026-12-16, slot e, branch theta-gtopen-batch)

GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0) at 59cee542f (v1.44.3), read-only in `vendor/GTOpen`, and its
PRs #216-#230. Kevin approved the batch on 2026-12-16. Policy (CLAUDE.md, `NOTICE`): GTOpen's ideas are re-implemented
in theta's own design and credited; code is copied only where it fits theta's layout cleanly and a rewrite would
merely duplicate it. **Nothing was copied in this batch** (each section says why), so the paper's credit line stays
"ideas, not code, from GTOpen".

Timings: M3 Pro (11 cores), release builds, under the shared benchmark lock but on a machine other agents kept busy
(load average 9-16 during the runs, stated per table).

## 1. WHY about 5x faster on flops and turns, the same bits (#229)

**GTOpen** split the gain per hand of the acting player instead of one EV walk per piece of the other range: up to
32 hands of the actor walked against every opponent hand at once (`traverse_reply_against`), a hand with a fixed
best reply carried down its one line; 179 s -> 3.3 s on a wide flop, answers within 2e-7 bb.

**theta before** (`crates/theta-postflop/src/why.rs`): per piece of the opponent's range (one combo, or its suit
orbit on an isomorphic tree), one `br_walk` of the base action's subtree and one per reply to the target, each walk
carrying a full-length opponent reach vector that is zero outside the piece; the pieces in parallel.

**theta now** (`crates/theta-postflop/src/why_walk.rs`, re-implemented in theta's walk, not copied): one walk for 16
pieces at once. Each column of the walk is a piece and carries only its few hands and their reach, so the tree,
both average strategies, the chance nodes' twin / mirror bookkeeping and the parallel splits are read once per 16
pieces, and nothing is spent on the opponent's other hands. A one-combo piece's showdown takes four values (win /
lose / tie / blocked, each the same f64 expression as the sweep's) placed by a binary search in the strength order;
its fold two. GTOpen's other half (a best reply carried down one line) does not apply: theta's split uses the
average strategy after each action on both sides (the EVs the grid shows), which mixes.

**Same answers, to the bit.** Per column the arithmetic is `br_walk`'s in the same order (f32 values, `o += c * s` at
the traverser's decisions, copy + add in child order at the opponent's, `chance_sum`'s f64 sums with the same twins
and mirrors, terminal values from f64 sums of the piece's reach). For a one-combo piece those sums hold one f32
number, so they are exact; for a suit orbit (2-6 combos) the f64 sum of a few f32 numbers is exact in practice. Checked:

- test `why_walk_matches_the_piece_walks`: every gain, part and "who" number bit-identical to the piece-by-piece
  reference (`Game::why_by_pieces`, kept for the test and the bench) on a river, a reduced turn tree and an
  isomorphic flop (suit orbits, mirrored runouts), at both decisions;
- `examples/why_bench.rs` (both methods on the same solved game, every number compared): 0 numbers differing on all
  spots below;
- golden cases `postflop_exploit_trust_why` and `postflop_report` (WHY on a river and per flop) unchanged.

**Measured** (`why_timing.txt`; `why_bench SPOT ITERS both`, AcJd6s / Kh7d2c5s / Kh7d2c5s9h, BB defend 432 combos
vs BTN open 333, pot 1000, stack 3500, isomorphic build; seconds for one `Game::why`, best of 1-5; load 9-16):

| spot | decision | hands / pieces | before (piece walks) | after (batched) | speed-up |
|---|---|---|---|---|---|
| flop AcJd6s, 75 % + all-in, 100 it. | OOP root | 417 / 309 | 16.88 s | 3.51 s | 4.8x |
| same | IP after check | 309 / 417 | 14.28 s | 2.73 s | 5.2x |
| turn Kh7d2c5s, 33/75 % + all-in, 200 it. | OOP root | 419 / 325 | 0.304 s | 0.064 s | 4.8x |
| same | IP after check | 325 / 419 | 0.170 s | 0.035 s | 4.9x |
| river Kh7d2c5s9h, 300 it. | OOP root | 391 / 313 | 3.2 ms | 2.8 ms | 1.1x |
| same | IP after check | 313 / 391 | 2.7 ms | 2.4 ms | 1.1x |

The first version of the batched walk (showdown values chosen per hand with comparisons) took 4.06 / 3.10 s on the
flop; the strength-order placement made it 3.42 / 2.65 s (same run, before the reference). Batch sizes 4-64 timed the
same within the noise of the loaded machine; 16 kept. The river is too small to gain (a few milliseconds either way).
Where the time is now: the per-column work at every node (hero values times strategies, chance sums), which is
`pieces x hands` per node in either design; terminals no longer dominate.

## 2. Leaf net: subnormal weights flushed at load; no dead units to free (#227)

**GTOpen** found nine in ten weights of its shipped nets around 1e-40 (subnormal, left by weight decay on unused
units of ~1,200-unit layers), multiplied on a slow path by x86 processors; at load it sets weights below the smallest
normal f32 to 0 and removes hidden units nothing reads or that are always 0. A refresh went from 16.5 s to 0.11 s.

**theta** (`crates/theta-preflop/src/realize/leafnet.rs`): 5 nets of 31-48-48-1 (19,685 weights and biases), trained
with light weight decay (1e-5). Measured on the shipped file (test `shipped_net_has_no_dead_weight`): **56 subnormal
weights (0.3 %), no dead hidden unit** (every unit fed and read). So there is nothing to remove and no memory to free
(the net is 80 KB; peak RSS of a leaf-net solve 581 vs 586 MB, run-to-run noise). theta now does GTOpen's first step
(re-implemented, `LeafNet::flush_subnormals` at load; the file is unchanged): the outputs are the same to the bit
(test `flushing_subnormals_keeps_every_output`: all 169 rows of 400 made-up spots). On this Mac it changes no time
(arm64 multiplies subnormals at full speed); on x86 it removes 56 slow multiplies per row, unmeasured here.

## 3. Leaf-net refresh 10x faster, the same answers; multi-player "on a card" does not apply (#228)

**GTOpen**: (a) its CUDA static-table writer launched one block per reach table instead of eight; (b) heads-up
terminals sum every hero class over the opponent's classes at once (loops swapped so the 169 sums run side by side,
same additions in the same order, AVX2); (c) timers for each step of a leaf refresh.

**Mapping onto theta.** (a) theta's preflop engines have no GPU path (Metal is postflop only), so there is no table
writer to change. (b) theta's heads-up preflop terminals are in the Monte Carlo / Nash summation code (another
stream's, not touched); the same trick fits the leaf net's own forward pass, which is where theta's refresh time was.
(c) The refresh's progress line now says where its time goes: `realization round N: K heads-up ends valued by the
leaf net (ranges X s, net Y s on T threads)` (stderr only; API output unchanged).

**Where the time went** (`refresh_args.json`: Octopi's 8-max 20bb tree script, ante 0.125bb each, on top, ChipEV,
leaf net, 2 rounds of 2M deals; 381 heads-up ends per round): reading the ranges of the ends 0.1 s; the net 3.3 s,
one end after the other, ~8.7 ms per end (2 x 169 rows x 5 nets, each row its own allocation and one sequential sum
per unit).

**theta now** (re-implemented): the ends valued in parallel on the realization threads; the rows 8 at a time
(`Mlp::forward_rows`: per row the same operations in the same order, so the same bits, the 8 sums side by side so
they vectorise); the classes' combo shares and strengths computed once instead of per end.

| refresh of 381 ends (tables time per round) | before | after |
|---|---|---|
| `threads: 1` (deterministic run, seed 7, 400k deals) | 3.9 s (net 3.3 s) | 1.45 s (net 1.3 s) |
| `threads: 4`, 2M deals | 3.9 s | 0.4 s (ranges 0.1 s, net 0.3 s) |

**Same answers**: the deterministic run (`threads: 1`, seed 7) gives the same JSON before and after except timing
text (every EV, strategy and realization table); tests `batched_rows_predict_the_same_bits` (300 spots' rows,
batched vs one row) and the leaf-net tests. Load average 15-21 during these runs.

## 6. GPU runtime layer for Linux and Windows: CUDA and HIP (#220)

**GTOpen** (#220, a contributor's PR, closed without merging): `gpu_rt`, one runtime over CUDA (`cudarc`) and AMD HIP
+ hipRTC (loaded with `libloading`), about 3,300 lines mirroring the `cudarc` API GTOpen's CUDA solver is written
against (contexts, streams, graphs, views), and a HIP smoke example.

**theta now**: `crates/theta-postflop/src/gpu_rt.rs`, feature `gpu-rt` (off by default; one optional dependency,
`libloading`, already in the lock file). Both vendors' driver and run-time compiler libraries are loaded when a device
is opened, through one table of function pointers (the two APIs have the same shape: `cuModuleLoadData` /
`hipModuleLoadData`, `nvrtcCompileProgram` / `hiprtcCompileProgram`, ...): open the first device (CUDA's primary
context, or `hipSetDevice`), compile kernel source written once in the CUDA dialect (hipRTC compiles it too; a
`THETA_GPU_CUDA` / `THETA_GPU_HIP` define for differences), device buffers (freed on drop), launches, synchronise.
`THETA_GPU_BACKEND` picks the vendor; `THETA_CUDA_LIB` and friends name libraries. Docs: docs/PLATFORMS.md "GPU runtime
for Linux and Windows"; README to-do updated. Metal stays the macOS path, untouched.

**Re-implemented, not copied** (the policy's exception was considered here first): GTOpen's layer exists to let its
existing `cudarc` CUDA code also run on HIP, so most of it mirrors `cudarc` types theta does not use; theta's GPU code
is Metal and has no CUDA side yet. The part theta needs (load, compile, buffers, launch) is under 600 lines with its tests, in
theta's style. The PR is also unmerged contributor code, a weaker footing for copying.

**Checked** (this Mac has no CUDA or ROCm, so **untested on real hardware**):

- compiles for `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`
  (`cargo check -p theta-postflop --features gpu-rt --tests --target ...` with `scripts/cross-check.sh`'s stub C
  compiler) and on macOS;
- unit tests without a GPU (6 pass): backend names, library names per platform, the two symbol tables' shape, kernel
  source defines, argument bytes, and opening without a driver (an error naming every library tried, no panic);
- `smoke_kernels_match_the_cpu` (an axpy, bit for bit, and a per-block f64 sum within 1e-9) runs wherever a driver
  is found and skips here; `THETA_GPU_TEST=1` turns the skip into a failure for a GPU machine.

Not done: the DCFR kernels on this layer (the next step, on a machine with such a GPU, shipping only where faster).
