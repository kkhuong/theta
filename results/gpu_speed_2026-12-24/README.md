# Faster GPU postflop solves on NVIDIA (2026-12-24)

Branch `theta-gpu-speed-1224`. Heads-up first, then 3-way, on CubeCL's CUDA runtime.

**Ante structure**: none. Every spot starts postflop with the dead money in the pot (1000 chips; river_polar 100; the 3-way
spots 9 to 12). Chip EV unless a row says otherwise.

@@HEADLINE@@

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

@@CHANGES@@

## Before and after

@@TABLES@@

## Accuracy

@@ACCURACY@@

## CubeCL has no bounds checks on CUDA

CubeCL 0.11.4 inserts index checks in its WGSL, SPIR-V and C++ compilers only; its LLVM compiler, which its CUDA runtime uses, does
not (read in `cubecl-llvm`; checked and unchecked f32 kernels also timed the same on five spots). docs/PLATFORMS.md had said
CUDA runs checked at a cost of 6 to 8 %: that was the difference between two rented hosts. Since this branch a CUDA solve
starts only if the plan passes `subtree_plan::bounds::check`, as native Metal already required; a plan that fails is refused
with the reason and the CPU solves. The 3-way kernels have no such proof; they rest on the plan's construction and the tests.

@@REST@@
