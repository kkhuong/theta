# Faster GPU postflop solves on NVIDIA (2026-12-24)

Branch `theta-gpu-speed-1224`. 2-way first, then 3-way, on CubeCL's CUDA runtime.

**Ante structure**: none. Every spot starts postflop with the dead money in the pot (1000 chips; river_polar 100; the 3-way
spots 9 to 12). Chip EV unless a row says otherwise.

**Real-size trees were slow on the GPU because of how the tree was cut up, not because of the arithmetic.** On an RTX 4090
(CUDA), before against after, same machine, rotated runs:

| spot | before, ms per iteration | after | faster |
|---|---|---|---|
| flop, 33 / 75 % and a raise (1.8 M nodes) | 707 | 66.7 | **10.6x** |
| turn, four bets and a raise | 25.2 | 1.82 | **13.8x** |
| flop, one bet a street | 18.7 | 8.31 | **2.3x** |
| turn, 33 / 75 % | 0.785 | 0.390 | **2.0x** |
| river, six bets, two raises | 0.140 | 0.087 | **1.6x** |
| small river | 0.0598 | 0.0592 | 1.01x |
| 3-way river (two trees) | 1.93, 3.40 | 0.54, 0.92 | **3.6x, 3.7x** |
| 3-way turn (two trees) | 3.17, 7.67 | 1.97, 5.75 | **1.6x, 1.3x** |
| 3-way flops | 138, 170 | 138, 170 | 1.0x |

**The gain depends on how deep the stacks are, not on the flop** (the review's runs, six flop types and four turns, `raw/pod6_review_rtx4090`;
the first two rows above are one spot each):

| chips behind, in pots | real flop (33 / 75 %, a raise) | large turn (four bets, a raise) |
|---|---|---|
| 0.5 | 4.6 to 4.8x (three flops) | 2.2 to 2.3x (four turns) |
| 2 | 4.4 to 4.7x (six flops) | 8.6 to 9.1x |
| 4 | 9.9 to 10.2x (three flops) | not run |
| 8 | 17 to 19x (three flops) | 11 to 12x |

On a small card (RTX 2000 Ada) the same changes give 1.5 to 3.0x on 2-way flops and turns and 1.0 to 3.6x on 3-way: table below.

Exploitability after the same number of iterations is the same to about four digits, or inside the CPU's own rounding spread
where it differs (Accuracy, below). On CUDA the smallest river (river_polar, 0.03 ms) was 1.3x faster on
one host and 6 % slower on another (Review); no other spot became slower by more than 0.4 %. No solver default changed.

## The profile, before any change

RTX 4090, driver 580.126.09, a community pod with an AMD EPYC 7B13 (quota 27.2 CPUs). Raw: `raw/pod1_profile_rtx4090`.
`examples/gpu_profile.rs` times kernels with one part left out (`gpu_cubecl::probe`), all from one state after 60 iterations;
each share is a difference of two medians of five (three on the flop). The parts overlap on a GPU, so shares are a guide, not
an exact sum. "Top walk" is its own launch, timed alone; its time is also inside the other columns.

| spot | nodes, terminals | ms per iteration | launches | sweeps (showdowns, folds) | regret matching | updates | visiting nodes, reaches | of which the top walk |
|---|---|---|---|---|---|---|---|---|
| river_polar | 9, 5 | 0.028 | 0.027 (99 %) | ~0 | ~0 | ~0 | ~0 | ~0 |
| river | 33, 21 | 0.059 | 0.028 (47 %) | 0.027 (45 %) | 0.001 | 0.004 (6 %) | 0.001 | 0.002 |
| river_big | 141, 93 | 0.138 | 0.031 (22 %) | 0.070 (50 %) | 0.026 (19 %) | 0.010 (7 %) | 0.002 | 0.010 |
| river_wide (1081 hands) | 33, 21 | 0.151 | 0.028 (19 %) | 0.083 (55 %) | 0.025 (17 %) | 0.014 (10 %) | 0.001 | 0.028 |
| turn | 7,089, 4,570 | 0.769 | 0.021 (3 %) | 0.345 (45 %) | 0.061 (8 %) | 0.006 (1 %) | 0.336 (44 %) | **0.317 (41 %)** |
| turn_big (4 bets, a raise) | 40,575, 26,388 | 24.4 | 0.035 (0 %) | 15.7 (64 %) | 3.5 (14 %) | 2.0 (8 %) | 3.1 (13 %) | 0.37 |
| flop (one bet a street) | 191,844, 106,136 | 18.1 | 0.035 (0 %) | 12.9 (71 %) | 2.2 (12 %) | 1.2 (7 %) | 1.7 (9 %) | 0.21 |
| flop_real (33 / 75 %, a raise) | 1,822,974, 1,134,064 | **755** (the CPU: 176) | not split: one run a figure passed the time limit | | | | | |

What it says, in order of what it costs on real trees:

1. **The cut.** The planner never made more than 256 units, whatever the tree. On turn_big one unit had 2,116 of the 26,388
   terminals and the whole card waited for it; asking for 1,024 units gave 4.2 ms and the same bits. On flop_real this made the
   GPU four times slower than 27 CPU threads.
2. **The one top walk.** Everything above the units was one workgroup's serial walk: 41 % of a small turn, and the reason more
   units did not simply help (turn with 1,024 units: 2.4 ms against 0.77).
3. **One workgroup per multiprocessor.** The kernel uses 128 registers a thread (and spills 72 to 336 bytes), the most the
   driver allows 448 threads, so a multiprocessor holds one workgroup, which spends most of its time waiting for memory.
4. **Launches** are 47 % of a small river (four an iteration, about 7 us each) and nothing on a turn.
5. **Each `iterate` call** added about 0.2 ms on river, 0.3 to 0.4 on river_big and river_wide and 0.5 on the turn (steps of
   10 iterations against 400): marks for every value row uploaded, a wait, every value row read back.
6. **Set-up**: the first launch compiles the kernel, 1.0 to 1.7 s on rivers, 1.8 to 2.7 on turns, 3.2 to 5.1 on flops.
   flop_real then took 3.1 s of set-up and 1.3 s for each copy of the sums back to the CPU.
7. **3-way**: the terminal kernel is 68 % of a river's kernel time, 72 % of a turn's, 89 and 93 % of the flops', by the
   kernel's own profile (a wait round every launch). Double-float sums cost 1.5 to 1.8x f32. A river's 89 terminals ran in
   8 depths, one after the other.

Also tried in the profile and not taken:

- **The node cache** (`THETA_CUBECL_CACHE=1`): 1 to 17 % slower on every spot but river_polar (2 % faster). It stays off.
- **The plane sweep** (`THETA_CUBECL_PLANE=1`): 2 to 14 % faster than the old kernel, but nearly 3x slower on river_polar, and slower
  than the default with two hands a thread (turn_big 2.44 against 2.11 ms). Not taken.
- **f32 sums instead of double-float**: 0 to 32 % faster in the profile. Not taken: nothing here proves them accurate enough.
- **CubeCL's unchecked launch**: no difference on CUDA, because the checked one checks nothing there (below).

## The changes

1. **The tiered cut** (`subtree_plan/tiers.rs`, CubeCL). Units are small and hold one river board each; the nodes above them are
   cut into tiers of walks that run side by side, one launch a tier; the sizes are the least of an estimate that knows the
   card's multiprocessor count. *Why it helped*: the largest unit no longer holds up the card, and the serial top walk is gone
   (turn: 0.32 to about 0.05 ms). An upper walk also reads its leaves without asking for their reach, and a card over leaves
   sums eight at a time. Same bits as any other cut.
2. **The walk as a loop** (`gpu_cubecl/flat.rs`), with two hands a thread, for trees of at least 5 terminals per
   multiprocessor. `visit` was inlined once a level with a sweep in each copy: 128 registers, 395 KB of PTX on turn_big. The loop
   needs 72 registers at one hand a thread and 90 KB. *Why it helped*: two workgroups fit a multiprocessor, so one computes
   while the other waits for memory. *Where it did not*: rivers have too few units to fill the card, and the loop is 1.1 to
   1.7x slower there, so they keep `visit` (crossover measured between 409 and 722 terminals on this card).
3. **Less traffic per step.** Only the root's value row is read back after a step (a mark is NaN and carries up from any walk that did
   not run), and large trees' marks are written by the device. *It helped less than hoped*: a step of 10 iterations adds
   0.30 ms on the turn instead of 0.54, but 0.18 on the small river instead of 0.20 (pods 2 and 1, different hosts), so what is
   left is CubeCL's own round trip. A new game's zero rows are written by the device, and rows are copied on every core: on
   flop_real set-up fell from 3.1 to 1.7 to 2.2 s, and a check's copy of the sums from 1.3 to about 0.35 s.
4. **One kernel per workgroup width.** A row of hands is padded to the workgroup's width, so the same tree on another board does
   not compile again. This costs nothing measurable. *Tried and dropped*: rounding the levels and actions up to 4 as well, to
   share kernels between trees; it cost 8 % (turn_big), 12 to 19 % (turn) and 41 % (flop) (`x_sizes.txt`).
5. **3-way: a pass's terminals at once** (`Plan3::fused`), where their value rows fit in 128 MB; 512 units instead of 256 for
   launches with fewer terminals than multiprocessors; no wait between checks. *Why it helped*: a terminal needs only the
   reaches, so a river's 8 depths of terminals need not wait for one another. *Where it did not*: a flop's terminals already fill the
   card depth by depth, and stay as they were. Same bits.

## Before and after

Full tables with spreads, storages, ICM, exact bunching and Vulkan: [summary.md](summary.md) (from `summary.py`). Each figure is a
fresh process; before and after are rotated every repeat. "Before" is the public mirror's main 61deea21 (the same kernels as
this branch's start) with this branch's bench. The turn, flop and 3-way rows are from the code one small commit before the
last (which removed the tiers' code from river kernels and copies small marks from the host); the river rows were measured
again on the last (`ab_rivers_final.jsonl`).

- **Storages** (turn, turn_big): low_memory 2.3x and 15x, 16-bit 1.8x and 12x, compact 1.7x and 12x. ICM turn 2.1x. Exact
  bunching: turn 1.2x, river 0.4 % slower (0.3497 against 0.3511 ms; its terminals are a direct loop these changes do not touch).
- **Vulkan on the same card**: turn 1.75x, turn_big 8.1x, flop 1.6x, river_big 1.65x. The small river read 2 % slower (0.0756
  against 0.0771 ms, three runs each, overlapping). The review settled it with 12 longer pairs: 2 % slower (0.0693 against 0.0707 ms).
- **First solve of a shape** (kernel compile and first iteration): turns 1.1 to 1.8 s before, 0.5 after; flops 2.2 to 3.5 s before,
  0.6 to 0.8 after; rivers unchanged; river_polar 0.72 s before, 0.94 after (it is now one deeper unit).

Whole 2-way solves, seconds, set-up to written back, kernels already compiled, a check every 25 iterations
(different rented hosts, so the CPU's part is not comparable; `solve_*.txt`, pod 1's `hu_*.txt`):

| spot | before: iterations, seconds | after: iterations, seconds |
|---|---|---|
| river_big, to 0.3 % | 100, 0.021 | 100, 0.014 |
| turn, to 0.3 % | 125, 0.18 | 125, 0.12 |
| turn_big, to 0.3 % | 275, 7.2 | 275, 0.92 |
| flop, to 0.3 % | 75, 2.96 | 75, 1.76 |
| flop_real | 125 (0.663 %), 111 | 150 (0.454 %), 17.6; 200 (0.217 %), 25.2 |

On flop_real about 40 % of a solve is now the host: set-up, copies of the sums at each check, the CPU's checks.

### A small card: RTX 2000 Ada (70 W, 22 multiprocessors)

Driver 595.112.13, EPYC 7352 host (5 threads for the CPU's figures), same comparison (`raw/pod4_before_after_rtx2000ada`), ms per iteration:

| spot | before | after | faster | this host's CPU |
|---|---|---|---|---|
| flop_real | 799 | 397 | **2.0x** | - |
| flop | 71.8 | 47.2 | **1.5x** | 125 |
| turn_big | 28.5 | 9.35 | **3.0x** | 28.5 |
| turn_big, 16-bit | 32.2 | 11.9 | **2.7x** | - |
| turn | 2.71 | 1.56 | **1.7x** | 5.37 |
| river_big | 0.152 | 0.100 | **1.5x** | 0.385 |
| river_wide | 0.160 | 0.155 | 1.03x (runs overlap) | - |
| river, 12 longer pairs | 0.0641 | 0.0629 | 1.02x | 0.095 |
| river_polar, 12 longer pairs | 0.0327 | 0.0294 | 1.11x | - |
| 3-way river, river_big | 1.99, 4.22 | 0.558, 2.49 | **3.6x, 1.7x** | - |
| 3-way turn_mid, turn | 9.43, 29.3 | 8.36, 27.8 | 1.13x, 1.05x | - |
| 3-way flop, label | 751, 915 | 752, 919 | 1.00x | - |

Nothing is slower than its run-to-run spread. The gains are smaller than on the 4090, most likely (not profiled here) because a card with fewer multiprocessors is
filled sooner: it had less idle time to win back. The first five short pairs of river_polar read 0.94x with overlapping runs, so it and
the small river were run again, 12 pairs ten and five times as long; those settle it. The CUDA tests were not run on this card.

## Accuracy

- **The cut and the walk change no bit.** `cut_and_flat_keep_the_bits` compares six combinations of cut and walk with the old ones on
  f32, low_memory, compact, 16-bit, locked, reduced and bunched games; it passes on software Vulkan and on CUDA. On the 4090
  the bits also stayed equal over 275 iterations of turn and turn_big at one workgroup size.
- **Two hands a thread changes the last bits**, because the prefix sums are then added in other groups (as the plane sweep's
  always were). Whether that matters: turn_big, 24 runs each, the ranges nudged by one f32 step in 23 of them:

  | turn_big | iterations to 0.3 % (mean) | exploitability at 300 iterations, % of the pot: median (least-most) |
  |---|---|---|
  | CPU | 249 | 0.188 (0.150-0.346) |
  | GPU, a hand a thread (as before) | 247 | 0.193 (0.159-0.232) |
  | GPU, two hands a thread (now) | 242 | 0.188 (0.162-0.314) |

  One run in 24 missed 0.3 % by iteration 300 on the CPU and one with the new kernel. On the flop, four runs each, CPU and GPU agree within
  0.0013 % of the pot at every check.
- **CUDA tests** (RTX 4090, final code, `tests_cuda.txt`): 46 pass, 1 fails, 2 ignored. The failure is **not from this work**:
  `gpu_cubecl_cuda_bunching_matches_the_cpu_kernel`, exact bunching on a turn in low_memory, 10 iterations: 8.93487 against the CPU's
  9.25983, bar 0.01. The untouched starting code gives the same 8.93487 on the same card (`bunching_base.txt`). It passes on
  software Vulkan. Open; the bar was not touched.
- **Software Vulkan** (lavapipe, here): 59 pass. `realize::tests::gpu_flop_solve_matches_the_cpu` cannot run in this container (one
  315 MB buffer, the adapter allows 128 MB), before this branch either; it passes on the 4090. The 3-way solver tests are
  skipped on Vulkan by design; the fused terminals' bit test runs there in f32.

- **After the merge with main** (54de9114, 2026-12-24 evening; dead-card rivers on by default; `raw/pod7_merged_rtx4090`, RTX 4090, driver 595.112.13,
  EPYC 7543P): 67 CUDA tests pass, 3 are ignored, 1 fails, the bunching one above, whose fix is on `theta-cuda-bunching-low-memory`. The speed held: turn 0.391,
  turn_big 1.83, flop 8.18, small river 0.063 ms per iteration. The merge needed one change git did not show as a conflict: `flat.rs` steps over the hand
  permutations by `PERM_ROWS`, 7 rows since dead-card rivers, not 6. With 6, `cut_and_flat_keep_the_bits` fails.

## CubeCL has no bounds checks on CUDA

CubeCL 0.11.4 inserts index checks in its WGSL, SPIR-V and C++ compilers only; its LLVM compiler, which its CUDA runtime uses, does
not (read in `cubecl-llvm`; checked and unchecked f32 kernels also timed the same on five spots). docs/PLATFORMS.md had said
CUDA runs checked at a cost of 6 to 8 %: that was the difference between two rented hosts. Since this branch a CUDA solve
starts only if the plan passes `subtree_plan::bounds::check`, as native Metal already required; a plan that fails is refused
with the reason and the CPU solves. The 3-way kernels have the same check since the review (`gpu_multiway_cubecl::bounds`).

## Not done, not checked

- **Metal**: timed on an M3 Pro and proposed as the default, [METAL.md](METAL.md). The loop walk is not ported: Metal sends 2-way turns and
  flops to its breadth-first kernel.
- **`auto` for 3-way** still starts at 10,000 decisions. The measured rivers (65 decisions and up) now beat the CPU per iteration;
  lowering the minimum is a default, so it was left alone. 2-way `auto` follows `theta tune`, which must be run again.
- **AMD and Intel cards, Windows / DX12**: not run.
- **Next, by the profile**: the terminal sweep (now most of every real tree); folds that skip the sorted row; a GPU best
  response, so that a check needs no copy of the sums; the 3-way terminal kernel's double-float work on flops. CubeCL can
  keep compiled kernels on disk (feature `persistence`), at the price of an SQLite dependency; not tried.

## Reproduce

`scripts/gpu-cloud/gpu_speed_session.sh` in a pod runs `gpu_speed_jobs.sh` (its header names the commits of the earlier job lists);
`examples/gpu_profile.rs` has the profile, variants, whole solves and the rounding trace; `gpu_ptx_info.c` the registers.

**Cost**: about $1.62 of Runpod by the ledger's estimates (rate x minutes): $0.170 for the profile, $0.12 for a host whose network was too slow to use, $0.489
for the first changes, $0.727 for the before / after on the 4090, $0.116 for the RTX 2000 Ada.

## Review (2026-12-24, independent)

Reviewed: everything up to `b1b3360b`, then the Mac script `56b3e407`. Raw: `raw/pod5_review_rtx4090` (RTX 4090, driver 595.112.13, Ryzen 9
7950X; "before" = the mirror's 61deea21, fresh alternating processes).

**Fixed**

1. The 2-way bounds check accepted plans the loop walk cannot run safely: a chance node without children, a depth that hides a
   level (the loop's arrays are indexed by it), an upper walk whose depth is not its node's, one that starts at a leaf, passes
   without the root's walk. No plan of the tests had one. Each is refused now, with a test.
2. The 3-way kernels had no check. `gpu_multiway_cubecl::bounds` proves every index they compute, on every CubeCL runtime and in release
   builds; 28 broken plans are refused in its tests. It costs 0.02 ms a solve on a river, 0.6 on a small turn, 28 on a flop of 820,000 nodes.
3. The update rule (discounts, averaging, locks, last iterate, packed rows) was written twice. Both walks now call `flat::close`; the
   timings below are within a few per cent of the ones before it. The same-bits test also covers rake and tournament payouts.
4. A cached leaf of an upper walk used its ordinal as a coefficient's index (CubeCL with the cache on, native Metal always): the
   value was never used, the read could pass the table. Guarded in both.
5. Too little GPU memory was reported at the first iteration, under thousands of lines of skipped launches. It is one line at set-up now, with the
   cause and what the game needs, and the CPU solves. On CUDA and software Vulkan; smaller games after it in the same process solve
   normally (`out/final/memory.txt`). It costs no measurable set-up time.
6. The Mac script and `gpu_bench`: several boards and stacks, and an early exit of `awk` that could end the script.

**Measured again, final kernels** (ms per iteration, median; five pairs, flop_real three, storages two, 3-way three and its flop two)

| spot | before | after | faster |
|---|---|---|---|
| flop_real | 734 | 69.9 | **10.5x** |
| flop | 18.9 | 8.28 | 2.3x |
| turn_big: f32, low_memory, 16-bit, compact | 25.4, 24.1, 29.2, 27.9 | 1.84, 1.60, 2.33, 2.35 | **13.8x**, 15.1x, 12.6x, 11.9x |
| turn: f32, low_memory, 16-bit, compact | 0.796, 0.809, 0.939, 0.931 | 0.396, 0.381, 0.554, 0.555 | 2.0x, 2.1x, 1.7x, 1.7x |
| river_big, river, river_wide | 0.141, 0.0605, 0.154 | 0.0867, 0.0590, 0.150 | 1.6x, 1.03x, 1.03x |
| river_polar | 0.0266 | 0.0283 | **0.94x** |
| 3-way river, river_big | 1.94, 3.10 | 0.435, 0.853 | 4.5x, 3.6x |
| 3-way turn_mid, turn, flop | 3.13, 7.62, 140 | 1.89, 5.63, 140 | 1.65x, 1.35x, 1.0x |

These are one flop and one large turn at one stack each. By flop type and stack (`ab_flops_stacks.jsonl`; RTX 4090, driver 595.112.13, EPYC 7443;
"before" = main 6b9cdc1f1; two alternating pairs a cell; ms per iteration):

| spot | chips behind | rainbow Kh7d2c | connected 6c5d4h | two-tone 9h8h5d | monotone Ah9h5h | paired KsKd5h | trips 7c7d7h |
|---|---|---|---|---|---|---|---|
| real flop | 500 | 24.3 to 5.07, 4.8x | - | 23.2 to 5.06, 4.6x | 22.8 to 4.95, 4.6x | - | - |
| | 2,000 | 164 to 35.9, 4.6x | 165 to 35.4, 4.7x | 155 to 33.9, 4.6x | 153 to 34.7, 4.4x | 164 to 35.3, 4.6x | 153 to 34.4, 4.4x |
| | 4,000 | 682 to 66.7, 10.2x | - | 644 to 64.6, 10.0x | 636 to 64.4, 9.9x | - | - |
| | 8,000 | 2,314 to 123, 18.8x | - | 2,050 to 121, 17.0x | 2,066 to 119, 17.3x | - | - |
| large turn (+ 5s; 2c; 2h; 2c) | 500 | 0.678 to 0.309, 2.2x | - | 0.679 to 0.306, 2.2x | 0.686 to 0.308, 2.2x | 0.701 to 0.309, 2.3x | - |
| | 2,000 | 8.46 to 0.951, 8.9x | - | 7.94 to 0.921, 8.6x | 7.81 to 0.909, 8.6x | 8.34 to 0.918, 9.1x | - |
| | 8,000 | 35.9 to 3.02, 11.9x | - | 34.5 to 3.10, 11.1x | 34.4 to 2.97, 11.6x | 35.8 to 3.02, 11.9x | - |

The dead money is 1,000 chips. Exploitability before and after is the same to three decimals in every cell. Not covered: the cells marked "-", unequal
stacks (2-way chip EV counts only the shorter one), 3-way flops by type.

**Accuracy** (`accuracy.jsonl`, `accuracy_flops.jsonl`; 60 turn cases to 1,000 iterations, 8 flop cases to 300, all measured on the CPU). In
f32 (chip EV) the GPU ends at 0.003 to 0.012 % of the pot on every board, with locks, rake and bunching, the CPU at 0.003 to 0.013 %; ICM
ends as close, one board 25 % above the CPU, one below it. The low-memory and compact last iterates spike now and then on both devices. A reduced answer written out on the full tree has the
gain reported for it, to the digits printed, in every GPU case; its twin hands are equal.

By flop type and stack (`accuracy_flops_stacks.jsonl`: the six flops at 500, 2,000 and 8,000 chips behind, one bet a street, 300 iterations) the GPU ends
within 0.0008 % of the pot of the CPU in all 18 cells.

**Suit twins on trees solved in full** (a full tree, or exact bunching, which expands a reduced one) drift apart on the GPU; the CPU's f32 and
16-bit solves keep them equal. This work did not cause it: a hand a thread on the old walk gives the same differences (`twins_*.jsonl`). The largest is
most of a strategy, at hands that hardly get there; weighted by reach, twins differ by 0.01 to 0.04 % of play, and the true gain is as good
as the CPU's. Reduced trees, the default, keep them equal.

**Memory**: the same before and after (flop_real 7,834 and 7,838 MB in use, the others equal).
**CUDA tests**, first session: 46 pass, 1 fails (`gpu_cubecl_cuda_bunching_matches_the_cpu_kernel`, as on main), 2 ignored.

**On the merge with main** (6b9cdc1f1, the merge train of 2026-12-24):

| check | result |
|---|---|
| CPU workspace suite | 1,802 pass, 0 fail, 34 skipped |
| CUDA (RTX 4090), the final kernels | 52 pass, 0 fail, 3 ignored; all six 3-way schedules, the refused broken plan, the bunching test as `theta-cuda-bunching-low-memory` 45dd4f7b has it |
| software Vulkan | 66 pass, 1 fails: `gpu_flop_solve_matches_the_cpu` needs one 315 MB buffer, which lavapipe cannot make (passes on the 4090); 3-way solver tests skip themselves; the 25 that touch the last change again, the same one fails |
| Metal (M3 Pro, 70ddbf3a, `theta-mac-checks-1224`) | 125 pass as shipped, 125 with the tiers on, 36 with the fused terminals on |
| doctests, clippy (no warning on this branch's lines), check-arch, check-docs, secret-scan, path-scan | clean |

Until `theta-cuda-bunching-low-memory` merges, its test's old form fails on CUDA here as on main.

**Not checked**: timings on Metal (both new paths stay off there); AMD, Intel, Windows; flop types by stack for 3-way; `theta tune` with these kernels
(its measurements are out of date after this); the bounds check of the 2-way kernel is required on CUDA only in release builds, so before CubeCL's
Vulkan path moves to SPIR-V (`theta-no-wgsl`), which checks nothing either, it has to be required there too.

**Cost of the review**: $1.16 of Runpod ($0.07, $0.45, $0.64), ledger estimates.

**Verdict: READY.** Kernels at 1902f9ada; what follows it is text and results only.
