# Subtree-major GPU kernel: built, measured, not merged (2026-12-18, slot a)

**Update 2026-12-19: merged as the `device: "gpu"` kernel** (the owner's OK), with the breadth-first kernel as the
fallback for exact bunching, compact storage and ranges under 64 hands; `auto` unchanged. See [merge/](merge/README.md).

docs/ROADMAP.md, "Next three", item 4 (approved 2026-12-18): a subtree-major Metal kernel for theta-postflop,
river first, **kept and merged only if it measures faster**, gates in order: (1) river, chip EV, f32: correct and
faster than the CPU per iteration on theta-check's river_polar / river_srp and bigger river trees, else stop; (2)
river ICM and exact bunching not slower than today's GPU path, then turn, low_memory and compact; (3) `auto` only
where measured faster.

**Outcome: stopped at gate 1. Nothing merged** (the code is `gpu_subtree.patch` here, and branch `theta-gpu-subtree`;
it applies to main c2012ae). The kernel is correct (CPU agreement at f32 noise, bit-identical across cuts and
repeats) and beats today's breadth-first GPU path 1.3-3.2x on every spot but the tiniest. But on theta-check's own
river spots it does **not** beat the CPU: river_srp is a tie (1.00x), river_polar a loss. It does beat the CPU only
on bigger rivers (1.9x). On the turn it is 0.77x the CPU. `theta tune`'s device classes measure river_srp and
turn_srp, so `auto` would not have changed anywhere.

**Ante structure**: none; every spot starts postflop, the pot dead money at the root (1000 chips; river_polar 100).

## The design

`theta_postflop::gpu_subtree::SubtreeSolver` (feature `gpu`, macOS), beside the breadth-first `gpu::GpuSolver`
(the reference, unchanged):

- **Units.** The tree (flattened in pre-order) is cut into subtrees of about equal work: the unit with the most
  terminals is split at its root (the root becomes a *top* node, its children units) while that lowers an estimate
  of the time per pass, `largest unit's terminals + 0.5 x (top nodes + units)` (the units run side by side, then one
  threadgroup walks the top). River_srp: 7 units under 2 top nodes; river_big: 15 under 2; turn_srp: 250 units (river
  subtrees and turn terminals) under 11.
- **One pass = two dispatches.** `walk` with one threadgroup per unit, then `walk` in top mode with one threadgroup.
  A unit's threadgroup first computes its root's reaches from the ranges along the path (regret matching of the top
  nodes on the way, the CPU's zero-reach rule at each), then walks the unit depth-first exactly as `fast::walk`:
  regret matching on entry, the children's reaches, terminal values, values back up, the DCFR update of the
  traverser's decisions on the way out. The top walk reads each unit root's value row (prefetched in parallel at its
  start) as a leaf.
- **Where the rows live.** Every thread owns one hand of each player (two when a range has more than 1024 hands:
  1081 hands = 544 threads x 2). A hand's numbers never leave its thread: the walk is a template instantiated per
  level (`visit<D>` calls `visit<D + 1>`, one call site per level), so each level's opponent reach, own reach,
  regret-matching denominators and the children's values (`buf[AMAX]`, written by constant index) are registers.
  Only a terminal needs the whole opponent row: it goes into **threadgroup memory** for the sweep, in strength order
  (`S`, n floats) and per card (`C`, each card's holders in strength order, 2n + 52 floats), plus the raw row for the
  same-combo term (`Rj`, n floats) and 32 chunk totals: **4n + 85 floats, 21.6 KB at 1326 hands**, under the
  threadgroup's 32 KB. When two sets fit beside 128+ node records (up to 950 hands) there are two, used by
  alternate terminals, so a terminal needs one barrier fewer. The rest of the 32 KB caches the unit's node records
  (32 bytes each) and terminal coefficients (16 bytes): 300 to 550 nodes per threadgroup, so the walk reads no node
  from device memory. The sweep's layout entries (each hand's positions in the sorted row and the card segments) of
  the fold layout and of the unit's one showdown board are loaded into each thread's registers once per unit, so a
  sweep reads nothing from device memory. So a river is solved without streaming any row through device memory: the
  regrets and strategy sums are read and written once per visit, as on the CPU, and the unit root's value row once.
- **The sweep** is fast.rs's (W, L and matched from prefix sums over the strength-sorted opponent row, minus the two
  cards' blockers, plus the same combo), parallel: each simdgroup scans a chunk of `S` and one card segment at a
  time (exclusive prefix, segment-local, so the card sums are as exact as the CPU's except f32), and every simdgroup
  scans the chunk totals itself (no barrier). Three barriers per terminal with one set of rows, two with two.
- **Working memory** beyond the game's own rows (wrapped in place, as `GpuSolver`'s): node table 32 bytes per node,
  the top table, sweep tables (28 bytes per hand per player per showdown board), coefficients (32 bytes per
  terminal), one value row per unit root and top node. turn_srp: **1.8 MB vs 29.6 MB** for the breadth-first path
  (which keeps a value row per node, a reach row per decision and the current strategy).
- **Supported:** chip EV with rake and utility tables (ICM, bounties: `gpu::terminal_coefs`, shared with
  `GpuSolver`), DCFR with sums (f32) and DCFR+ last iterate without sums (low_memory), chance nodes (turn and flop
  trees: river subtrees batched as units under the turn). **Not supported (refused with the reason; `GpuSolver`
  keeps them):** exact bunching, the compact storage's 8-bit rows, locks, 16-bit storage.

## Correctness (the safety layer)

`cargo test --release -p theta-postflop --features gpu --lib gpu_subtree` (with the patch), all against the CPU
kernel (fast.rs), which is the safe variant; the new unsafe sites (the Metal calls and shared-buffer views, 5 sites)
are in the patch's `safety/unsafe_sites.toml` entry:

| test | what | result |
|---|---|---|
| `subtree_matches_the_cpu_kernel` | DCFR with rake, 60 iterations: Ks7d2c5h9s (50 % bet) and Qh Jd 4c 4s 9h (33 / 75 / 150 %, cap 3), cut into 1, 4 and 48 units, over the game's arenas and over copies; 1081-hand ranges (two hands per thread); a turn (chance nodes in units and in the top tree) | rivers: exploitability equal to 4-5 digits, largest average-strategy entry gap 3.4e-6 to 8.8e-5; turn: reach-weighted mean gap 1.25e-3 vs the breadth-first GPU path's 5.77e-3 |
| `subtree_is_bit_identical_across_cuts_and_runs` | race detector: every cut (1, 4, 48 units) and every repeat gives the same bits (rivers, 1081 hands, turn) | identical |
| `subtree_matches_the_cpu_kernel_under_icm` | ICM 50/30/20, 300 iterations, river and turn, sums read between chunks | gains, values and root hand EVs within the breadth-first path's bars |
| `subtree_low_memory_matches_the_cpu_kernel` | DCFR+ last iterate, no sums, 200 iterations, river and turn | regrets >= 0 and finite; river exploitability 0.21859 vs 0.21860 |

Two findings on the way:
- **Turn ties.** A single low-reach average-strategy entry can differ by up to 0.35 on a turn, on both GPU paths.
  The cause is actions whose values tie exactly in the CPU's f64 sums, which f32 splits; the gpu_compact results
  found the same. So the turn test bounds the reach-weighted mean gap, and requires it to be no larger than the
  breadth-first path's.
- **A race the bit-identity test now guards.** The top walk's value prefetch first read the cached node records
  before the barrier that publishes them, which gave wrong answers intermittently. Fixed, and the test was added
  for it.

## Gate measurements (night window, medians of 3 processes, `bench.sh` under `scripts/bench.sh lock --quiet`)

M3 Pro (14-core GPU), quiet machine (load under 3) 22:04, swap steady at 3.29 GB, 11 CPU threads. `gate1/summary.md`
(raw: `gate1/runs.txt`). ms per iteration; spots from `gpu_bench` (with the patch): river = theta-check's river_srp
(Kh7d2c5s9h, BB defend 416 combos vs BTN open, stack 2000, 33 / 75 % + all-in, cap 2), river_polar = theta-check's
(KcQd7h4s2c, KK,65s vs QQ, pot 100, stack 100), river_big = river_srp's board and ranges with 25 / 33 / 50 / 75 / 100
/ 150 % + all-in and raises 50 / 100 % + all-in, cap 3, river_wide = river_srp's tree with every hand for both (1081
combos), turn = Kh7d2c5s with river_srp's tree:

| spot | payoff | storage | nodes / terminals | units (top, largest) | CPU | breadth-first GPU | subtree GPU | vs CPU | vs breadth-first |
|---|---|---|---|---|---|---|---|---|---|
| river_polar | chip EV | f32 | 9 / 5 | 2 (1, 3) | 0.0012 | 0.0549 | 0.1264 | 0.01x | 0.43x |
| river (river_srp) | chip EV | f32 | 33 / 21 | 7 (2, 4) | 0.0615 | 0.1270 | 0.0614 | **1.00x** | 2.07x |
| river_big | chip EV | f32 | 141 / 93 | 15 (2, 12) | 0.2656 | 0.2397 | 0.1423 | **1.87x** | 1.68x |
| river_wide | chip EV | f32 | 33 / 21 | 7 (2, 4) | 0.2025 | 0.3365 | 0.1040 | **1.95x** | 3.24x |
| river | ICM | f32 | 33 / 21 | 7 (2, 4) | 0.0651 | 0.1702 | 0.0618 | 1.05x | 2.75x |
| river | chip EV | low_memory | 33 / 21 | 7 (2, 4) | 0.0651 | 0.1246 | 0.0588 | 1.11x | 2.12x |
| turn | chip EV | f32 | 7089 / 4570 | 250 (11, 49) | 2.2786 | 3.9774 | 2.9737 | 0.77x | 1.34x |
| turn | ICM | f32 | 7089 / 4570 | 250 (11, 49) | 2.2552 | 4.0003 | 2.9384 | 0.77x | 1.36x |
| turn | chip EV | low_memory | 7089 / 4570 | 250 (11, 49) | 2.5604 | 3.8031 | 2.7328 | 0.94x | 1.39x |

Agreement after the same iterations (`gate1/summary.md`, last block): mean gain and OOP EV match the CPU to the
printed digits on every river (e.g. river_big 0.0417 % pot, EV 377.8926 on all three), turn 2.3200 / 2.3197 % vs
CPU 2.3200 %.

Memory: the subtree kernel's working memory beyond the game's rows is 1.8 MB on the turn against the breadth-first
path's 29.6 MB, about 16x less. The design goal of bounding GPU memory by a batch of units, not the tree, holds.

## Why it is not faster (where a walk's time goes)

Probes by day (indicative, the machine shared; a throwaway build each), on single-unit walks:
- **A single threadgroup's walk is slow.** One unit walked with no other work: river_srp about 58 µs per pass,
  river_big about 300 µs. That is about 3 µs per terminal sweep on one GPU core.
- **Not the dispatches.** An empty kernel costs about 1.2-2 µs per dispatch.
- **Not a GPU clock effect.** 14 duplicate copies of a unit on 14 cores take the same time as one copy.
- **Not the rows.** Moving the per-depth rows into registers (the template walk) and caching the node records in
  threadgroup memory each helped 20-30 %.
- **Tried and dropped.** One combined scan for the sorted row and the card segments was slower (and less exact).
  Fewer threadgroup-memory bytes for two resident threadgroups per core gave no gain on the turn.
- **What remains.** Each terminal is a chain of a few dependent phases (write the row, two scans, read back) run by
  every simdgroup. A whole river has only a few terminals per unit, and the top walk is serial after the units.

So on a river of river_srp's size (21 terminals, 416 hands) the GPU's critical path is: the largest unit's 4 terminal
sweeps, plus the top walk over 2 top nodes and 7 unit roots, plus 2 dispatches, twice per iteration. That is about
60 µs, the same as 11 CPU cores doing the 42 sweeps at 1-2 µs each. With more terminals (river_big) or more hands
(river_wide) the CPU's work grows faster than the GPU's critical path, and the GPU wins about 1.9x. The turn
(4570 terminals per pass) is throughput-bound: about 330 sweeps per GPU core per pass at about 3 µs each, against
the CPU's tuned sweep. The breadth-first path is slower still on everything but the tiniest tree, because it streams
rows through memory.

## Not done, and why

- **Gate 2 and 3 not taken:**
  - Exact bunching and the compact storage's 8-bit rows are not in the kernel; it refuses them with the reason.
  - theta-study is not wired.
  - `auto` is unchanged: no theta tune class would choose this kernel over the CPU on this machine.
- **The one clear gain is not merged.** It beats the breadth-first path 1.3-3.2x where the user asks for
  `device: "gpu"`, and uses far less memory. That is the owner's call: the gate as set requires beating the CPU first.
  To merge it as the `device: "gpu"` kernel: apply the patch, route `Engine::gpu_start` to `SubtreeSolver` where it
  accepts the game, falling back to `GpuSolver` (a sketch: an enum with iterate / sync / finish). Keep
  `GpuSolver` for exact bunching, compact and trees under about 64 hands: river_polar is 0.43x the breadth-first
  path, where a 32-thread group scans 52 card segments one by one.
- **Discrete GPUs (ROADMAP cross-platform item 3)** were conditional on this winning on the Mac. The design's
  working memory (units, not rows) suits a card with its own smaller memory, and on a discrete GPU the per-terminal
  latency budget differs. Worth a measurement there before porting; not attempted.

## Files

- `gpu_subtree.patch`: the kernel and its tests:
  - `crates/theta-postflop/src/gpu_subtree.rs`, the new module, about 1450 lines;
  - `gpu.rs`, its helpers made crate-visible and `terminal_coefs` factored out;
  - `gpu_bench.rs`, `GPU_SUBTREE=1` and the spots river_polar / river_big / river_wide;
  - the unsafe-gate entry.
- `bench.sh`, `summary.py`: the gate benchmark (needs the patch's gpu_bench); `gate1/`: its outputs.
