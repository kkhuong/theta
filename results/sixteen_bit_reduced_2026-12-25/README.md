# 16-bit trees reduced on the GPU (2026-12-25)

A suit-reduced tree leaves out cards that another card stands for with two suits swapped. Every storage used it on the GPU but 16 bits, whose tree was written out in
full. Design: `results/cleanup_2026-12-25/1_matching_suits.md`, section B (branch theta-cleanup-plan). Two steps, a commit each.

## 1. River decisions are no longer tied

The kernels give suit twins (two hands that are each other with the suits swapped) the same value wherever a swap still holds on the board, because a left-out card is
read through them. Below a river decision no card is dealt, so nothing is read there; the CPU has always left rivers alone. The three 2-way kernels (native Metal's two,
CubeCL) tied them all the same: two waits per action. `subtree_plan::board_sym_mask` now says "none" on five cards, for all three.

**What it changes:** last bits of f32, low-memory and compact GPU solves on trees with suit twins. CubeCL on software Vulkan (f32 terminal sums: its compiler fails the double-float probe), river twins tied / not tied:

| Spot | Iterations | Regrets that differ | Largest difference, of the row's largest | Exploitability, % of the pot | EV, % of the pot |
|---|---|---|---|---|---|
| rainbow turn, f32 | 1, 10, 100 | 0 | 0 | the same | the same |
| two-tone turn, f32 | 1 | 0.08 % | 4e-7 | 73.98485 / 73.98485 | 60.02714 / 60.02714 |
| | 10 | 86 % | 0.26 | 13.97895 / 13.97655 | 50.54495 / 50.54561 |
| | 100 | 89 % | 0.46 | 0.22880 / 0.22987 | 51.12528 / 51.12536 |
| two-tone turn, low memory | 1 | 0.04 % | 4e-7 | 63.01371 / 63.01371 | 33.76410 / 33.76410 |
| | 10 | 52 % | 5e-5 | 15.35530 / 15.35531 | 49.60153 / 49.60153 |
| | 100 | 44 % | 0.34 | 0.51537 / 0.59923 | 51.11728 / 51.10186 |
| two-tone turn, compact | 1 | 0.57 % | 0.03 (a step of its 8-bit codes) | 63.01371 / 63.01371 | 33.76410 / 33.76410 |
| | 10 | 67 % | 1.3 | 15.45711 / 15.48431 | 49.61161 / 49.61160 |
| | 100 | 56 % | 1.1 | 1.02515 / 0.71010 | 51.11235 / 51.10689 |
| paired flop, f32 | 1 | 0.001 % | 1e-7 | 61.89041 / 61.89041 | 54.46745 / 54.46745 |
| | 10 | 88 % | 0.44 | 23.18759 / 23.18959 | 44.31598 / 44.31521 |
| | 100 | 90 % | 0.65 | 0.28774 / 0.28896 | 45.15145 / 45.15130 |
| monotone flop, low memory | 1 | 0.01 % | 2e-7 | 40.30480 / 40.30480 | 41.81082 / 41.81082 |
| | 10 | 60 % | 0.81 | 15.39507 / 15.40473 | 49.81994 / 49.81987 |
| | 100 | 50 % | 2.8 | 0.27079 / 0.31755 | 51.68951 / 51.68189 |

One iteration moves a few last bits. Later single regrets part for good, because where two actions are worth exactly the same the last bit decides which one a hand plays; the
answers stay together. (A last iterate jumps with the last bit, up or down: `bunching_spots::TIE_MOVES` holds the kernels to a median for that reason.) Times on this machine say nothing (software Vulkan, shared): not claimed.

Test: `a_river_decision_keeps_no_swap` (fails before).

## 2. 16-bit trees stay reduced

**Why they did not.** The strategy sums are rounded to 16 bits at random, each entry by its place in the row. Twins' sums are equal, their rounding was not, and a reduced
tree needs them equal.

**What it does now.** Both encoders (`encode16` in `gpu_subtree.rs` and in `gpu_cubecl.rs`, for both of its walks) draw a hand's rounding at the place of its first twin (the one with the lowest
index). That is the CPU's rule (`Game::tie_suit_twins`), with no wait and no memory more than any reduced tree takes. Whether the codes are the CPU's too depends on how the device's compiler
adds the sum up: see "The codes and the compiler" below.

- **On the way in** (`subtree_plan::prepare_full`): the CPU's own tie, once, for rows whose twins arrive apart. Nothing on the device would bring them together again.
- **On the way out** (`Game::check_twin_codes`, called by `GpuRun`'s `sync_strategy_sums`, `write_back` and `finish`): twins with different codes are an error, like any
  failed GPU step, from the first convergence check on. `device: gpu` then solves again from the start on the CPU and says so (`run.gpu_failure`), `gpu_only` is an
  error. Nothing of that solve is kept or saved.
- **Bounds:** a hand's first twin has to be one of the player's hands (`subtree_plan/bounds.rs::mirrors`).
- **Memory estimate and check:** the reduced tree's rows and nodes, as in f32.
- Still in full: exact bunching, device `both`. Still refused in 16 bits on every GPU: nodelocks, the last iterate, "trust the read", exact and separable bunching.

**Where this differs from the design:**

1. *A rainbow flop changes too.* The design expected today's kernel there. River cards that no hand and no flush can tell apart are merged on every board (dead-card
   rivers), and the full 16-bit tree wrote them out as well. So where the ranges leave cards out, a rainbow tree gets smaller and runs the kernel with mirrors: **that has to be
   measured.** With ranges that hold every card, a rainbow tree has none and its kernel is today's (checked: same rows, same gain to the last digit).
2. The check on the way out sits in `GpuRun`, one place for both kernels.
3. The design wanted the twin check in the 3-way and 4-way accuracy walks first. The 2-way walks have had it since 2026-12-24, so nothing here needs it. **3+ way still has none:
   if a writer forgot the tie there, the reported gain would be too good and nothing would say so.** It stays on the clean-up list.

### Double-float sums on devices with 32 KB of workgroup memory

A reduced tree keeps one more row of hands there. For ranges of some sizes that row takes the place of the second half of the double-float terminal sums, and the kernel uses f32 sums,
as it has done for reduced f32 trees; `run.gpu_sums` says which. Worked out from the kernels' own formulas, hands of the wider range:

| Kernel, workgroup memory | Double-float before (full tree) | Now f32 sums |
|---|---|---|
| CubeCL, 32 KB, a thread a hand | up to 728 hands | 673 to 728 |
| CubeCL, 32 KB, two hands a thread (big trees) | up to 896 | 799 to 896 |
| CubeCL, 48 KB (NVIDIA) | all | 1,217 to 1,326; with a thread a hand also 1,011 to 1,024 |
| CubeCL, 64 KB | all | none |
| Metal, 32 KB | up to 1,075 | 941 to 1,075 |

On rainbow boards this hardly happens: 673 hands that leave a card out are rare. There the row serves the dead-card rivers only, which move no hand: a kernel that adds them without the row would lose nothing there and save two waits per merged river. Not built; worth it if
rainbow measures slower.

### Tests

| Test | Before |
|---|---|
| `gpu_cubecl_*_16bit_suit_twins_stay_alike`, `subtree_16bit_suit_twins_stay_alike_on_every_spot`: every 16-bit spot, with and without bunching, still reduced after the solve, no left-out card walked on its own | failed: written out in full |
| `sixteen_bit_codes_are_the_cpus`: from the CPU's rows after 1, 3, 6 and 14 iterations, the kernel's next iteration gives the CPU's codes, every one, and every row's scale, on the reduced and on the full tree, done the way this device does its arithmetic (below); it prints which | - |
| `sums_made_again_are_the_cpus` (every machine): the CPU's update made again by hand is the CPU's own, on the reduced and on the full tree; with a product fused, codes differ, each by one | - |
| `a_device_that_divides_otherwise_is_judged_by_its_own_quotients` (every machine): a stand-in device with another division passes, and one code moved by one does not | - |
| `*_16bit_rounding_at_the_second_twin_is_caught`: a planted table that names the second twin fails that test on exactness | - |
| `*_16bit_twins_that_come_back_apart_are_an_error`: a planted table that names no twin | failed: no check |
| `a_16_bit_tree_stays_reduced_for_every_kernel`: rows with twins apart get tied, others are not touched | failed |
| `a_plan_with_an_index_out_of_range_is_refused`: a first twin that is no hand | failed |
| `suit_twins_2way`, GPU part: 16 bits with regrets rounded at random too, the answer written out on the full tree | not run before; it asks that the tree is still reduced |
| `a_16_bit_gpu_solve_is_built_and_counted_reduced` (theta-study) | not run before; its twin asked for the full tree |

### The codes and the compiler

On an M3 Pro the first version of that test failed (it allowed a share of other codes): one iteration from the CPU's rows gave up to 23 % other codes, each off by one, on the reduced tree **and on the full one**.

**Cause.** A new strategy sum is `old * decay + reach * play`. The CPU rounds `old * decay` and then adds. Metal's compiler fuses the two into one step with one rounding. Both are right and at most a unit in the last place apart. But a row's
rounding to 16 bits is seeded by the bits of its largest, first and last sum (`tree::dither_seed`), so where one of those three moves by its last bit, the whole row is rounded again. The CPU's update done with the
fused step gives the Mac's share of other codes to the last digit in all 36 cases of its log (three boards, reduced and full, iterations 2 to 7). At iteration 2 the sums are exact and nothing differs. An independent reader found the same line and the
same numbers.

It has nothing to do with the reduction, and it is no error: every rounding is unbiased whichever way it falls. So no kernel changes.

**CUDA** (RTX 4090, 2026-12-26) fuses the decay too, and one more product: the encoder's `x * factor` into the dither it adds. That moves no seed, only a code here and there: 60 of 40,432 on KsKd5h after iteration 4, in 38 rows, each by one. The CPU's step done so gives the 60, and 0 on the turn, as the card did; on the full
tree it gives 52. The rounding test (`encoder16_bits`) did not show it: most likely because its kernel is told at run time how to round, so that the product has several uses and stays apart.

**The test** therefore asks the device how it divides (Vulkan allows 2.5 units in the last place), tries what a compiler may fuse (`bunching_spots::Way`), and wants every code and every scale exact under one way, the same throughout, on the reduced tree and on the full one.
**NVIDIA's Vulkan driver** (the same card) fits no way: it divides inexactly, and not in the solver's kernel as in the small one that is asked (likely; not proven). What is the same on both trees is not the reduction's:

| | Iteration | Reduced, codes that are not the CPU's | Written out |
|---|---|---|---|
| all three boards | 2 | 0 | 0 |
| KsKd5h | 4, 7, 15 | 11.1, 12.8, 18.0 % | 10.5, 13.2, 18.1 % |
| Qh7h5h | 4, 7, 15 | 3.3, 20.4, 23.3 % | 3.6, 19.4, 22.3 % |
| the two together | | 14.7 % | 14.6 % |
| Kh9h5d2d (8 rows) | 4, 7, 15 | 18.7, 22.9, 17.7 % | 13.5, 15.7, 25.1 % |

No code is more than one off, and the eight random turns, solved on the card, report their true exploitability (`suit_twins_2way`; worst gap on CUDA 2.3e-6 % of the pot). So a device whose quotients are inexact, and only such a one, may fit no way if iteration 2 is exact on every board and tree, no code is two off, and the
reduced flops' share is at most 3 points above the written-out one's. A wrong place of rounding shows at iteration 2 (224 codes on that card).
`a_device_that_fits_no_way_is_held_to_the_looser_rule` plants four faults against this rule on every machine.

The first version, on software Vulkan and with three ways of adding up only:

Not the CPU's, of all codes at the flop and turn decisions,
for CubeCL on software Vulkan (which rounds first, as the CPU):

| Board | Codes | Iteration | Rounded first | Decay fused (Metal) | Play fused |
|---|---|---|---|---|---|
| Kh9h5d2d | 2,930 | 2 | 0 | 0 | 0 |
| | | 4 | 0 | 337 | 0 |
| | | 7, 15 | 0 | out | 0 |
| KsKd5h | 40,432 | 2 | 0 | out | 0 |
| | | 4 | 0 | out | 62 |
| | | 7, 15 | 0 | out | out |
| Qh7h5h | 28,704 | 2, 4, 7, 15 | 0 | out | out |

("out": the test stops asking once a way has failed.) The planted second twin: 244 of 2,930 at iteration 2, whichever way. On the Mac the test says `FusedDecay` (59811960f), and the planted fault fails it there too.

*Not proposed:* making Metal round first (contraction off in the kernel) would give the CPU's codes. It buys nothing but the same bits, and costs time in the innermost loop; no cost was measured.

**Does anything count on the CPU and a GPU having the same codes?** Read through, no:

| Where | What it needs |
|---|---|
| A saved 16-bit solve continued on another device | the rows as they are, twins alike (made so on the way in, checked on the way out). Which codes they hold does not matter |
| A GPU that fails midway | the CPU starts again from nothing |
| Fast, then Exact (`continue_fast`) | only continues a CPU solve, from its own state |
| A report split between CPU and GPU | each flop is solved whole on one device and its row names it; tests hold GPU rows to an accuracy bound, only CPU rows to the bit |
| Cache keys, spot ids | made from the question; device and storage are left out of the id on purpose, so an answer from either device serves |
| `device: both` (one solve on both, the only place where codes would mix) | refused in 16 bits |
| `same-bits.sh`, goldens, theta tune | compare CPU builds, CPU answers, and accuracy |

Written out on the full tree, eight random reduced turns (chips, rake, ICM; 60 iterations, regrets rounded at random too): the reported exploitability is the true one within 2.2e-6 % of the pot.

**Sizes** (counted; the bench's small flop `flop` and `turn`; every card is in some range). The device holds the rows and its working memory:

| Board | Rows in full, MB | Reduced, MB | Share | f32 reduced, MB |
|---|---|---|---|---|
| Ks7d2c | 260.9 | 260.9 | 100 % | 521.8 |
| Kh9h5d | 255.1 | 155.2 | 61 % | 310.5 |
| KsKd5h | 255.1 | 160.3 | 63 % | 320.7 |
| 7c7dAh | 246.6 | 155.0 | 63 % | 309.9 |
| 7c7d7h | 258.2 | 82.0 | 32 % | 164.0 |
| Qh7h5h | 259.9 | 74.9 | 29 % | 149.8 |
| Kh9h5d2d | 9.7 (on the device 11.6) | 7.1 (8.7) | 73 % | |
| Ks7s2c4c | 9.8 (11.8) | 7.2 (8.9) | 73 % | |
| Kh9h5h2h | 9.7 (11.6) | 4.5 (5.6) | 46 % | |

Rainbow with narrow ranges (`RANGES=narrow`): Ks7d2c 40.6 to 32.4 MB (on the device 67.2 to 54.5), Ks7d2c5h 1.55 to 1.13 (2.3 to 1.7), the same gain to the last digit printed.

On trips and monotone flops the full 16-bit tree was bigger than the reduced f32 one; now 16 bits is half of f32 everywhere.

## 3. Measured

**The bar was:** faster and smaller than the full tree on two-tone, paired and monotone flops, no slower on rainbow. Metal meets it. **An RTX 4090 does not on every tree:** some turns are 6 to 15 % slower per iteration there (below). The reduced tree stays in
every case, as decided on 2026-12-26: those cases cost 0.15 to 0.21 ms an iteration, take less memory, and nothing in the code changes. `measure.sh` compares both trees in one build (`ISO=0`: the full one) and runs the full one twice
per round, for the noise.

**Measured on an M3 Pro, native Metal** (d22f1e292, 2026-12-25; raw: branch theta-mac-checks-1224, `results/mac_checks_2026-12-23/raw/mac_ci_r16_d22f1e292`). Full / reduced is the time of an iteration on the full tree over the reduced one:

| Board | Ranges | Full / reduced | On the device, MB, full to reduced |
|---|---|---|---|
| Ks7d2c5h (rainbow turn) | wide | 1.00 | 63 to 63 |
| Ks7d2c5h | narrow | 1.34 | 12 to 9 |
| Ks7s2c4c (two suits twice) | wide | 1.28 | 63 to 46 |
| Kh9h5d2d (two suits twice) | wide | 1.29 | 62 to 46 |
| Kh9h5h2h (one suit) | wide | 1.98 | 62 to 29 |
| Ks7d2c (rainbow flop) | wide | 1.00 | 2,856 to 2,856 |
| Ks7d2c | narrow | 1.06 | 533 to 427 |
| KsKd5h (paired) | wide | 1.45 | 2,800 to 1,761 |
| Kh9h5d (two-tone) | wide | 1.52 | 2,795 to 1,703 |
| 7c7dAh (paired) | wide | 1.57 | 2,703 to 1,701 |
| 7c7d7h (trips) | wide | 3.07 | 2,821 to 898 |
| Qh7h5h (one suit) | wide | 3.07 | 2,845 to 822 |

Nothing is slower or bigger **on Metal**.

**Measured on an RTX 4090** (2026-12-26, an iteration in ms; raw: `results/gpu_tests_2026-12-26T0041_nvidia_geforce_rtx_4090/raw/c_*.txt`). No ante: postflop spots.

| Board | Ranges | CUDA: full, reduced | Full / reduced | Vulkan: full, reduced | Full / reduced |
|---|---|---|---|---|---|
| Ks7d2c5h (rainbow turn) | wide | 2.258, 2.257 | 1.00 | 2.658, 2.659 | 1.00 |
| Ks7d2c5h | narrow | 0.995, 1.140 | **0.87, slower** | 1.384, 1.590 | **0.87, slower** |
| Ks7s2c4c (two suits twice) | wide | 2.269, 1.932 | 1.17 | 2.662, 2.830 | **0.94, slower** |
| Kh9h5d2d (two suits twice) | wide | 2.239, 1.900 | 1.18 | 2.634, 2.806 | **0.94, slower** |
| Kh9h5h2h (one suit) | wide | 2.234, 1.703 | 1.31 | 2.634, 2.485 | 1.06 |
| Ks7d2c (rainbow flop) | wide | 84.40, 84.37 | 1.00 | | 1.00 |
| Ks7d2c | narrow | 21.66, 18.62 | 1.16 | 21.39, 19.04 | 1.12 |
| Kh9h5d (two-tone flop) | wide | **not measured** | | 74.8, 48.9 | 1.53 |
| KsKd5h, 7c7dAh, 7c7d7h, Qh7h5h (flops) | wide | **not measured** | | **not measured** | |

- **Slower, four cases:** the narrow rainbow turn on both, and the two turns with two suits twice on Vulkan. They cost 146 to 205 microseconds an iteration, and each takes less memory than the full tree. The cause was not looked for.
- **Not measured:** both steps ran out of their 15 minutes before the paired, trips and monotone flops, and on CUDA before the two-tone one. Metal has them all.
- **Memory on the device:** two-tone flop 2,806 to 1,709 MB, turn of one suit 62 to 29 MB.

### Is the gain worse on the reduced tree?

In that run the three suited turns had a gain 1.4 to 3.2 % worse on the reduced tree after 100 iterations (Ks7s2c4c 1.0535 / 1.0873, Kh9h5d2d 0.8425 / 0.8540, Kh9h5h2h 1.2046 / 1.2255 % of the pot); the flops, after 20, were equal. One pair per board. It is not the shared
rounding place: the CPU has always rounded twins there, and its two trees agree to 0.0004 in every pair below, with the same iterations to 0.3 %. What does differ on a GPU is the last bit of f32 values, as the two trees add the river cards up in another order; and the last bit
alone moves the gain by as much:

| CPU, 16 bits, eight copies of each turn | Mean gain after 100, full and reduced | Reduced worse in | One tree over the eight copies | Iterations to 0.3 %, both trees | Mean time to 0.3 %, full, reduced | The Mac's one pair |
|---|---|---|---|---|---|---|
| Ks7s2c4c | 1.0424, 1.0424 | 3 of 8 | 0.9971 to 1.0779 | 200.0 | 64 s, 45 s | 1.0535, 1.0873 |
| Kh9h5d2d | 0.8386, 0.8386 | 5 of 8 | 0.8192 to 0.8624 | 180.0 | 48 s, 36 s | 0.8425, 0.8540 |
| Kh9h5h2h | 1.2167, 1.2167 | 4 of 8 | 1.2016 to 1.2561 | 252.5 | 63 s, 30 s | 1.2046, 1.2255 |

(`gain_pairs.sh cpu`, two threads on a shared machine: the times only show that the reduced tree is not slower to the target. All lines: `gain_pairs_cpu.log`.) Five of the Mac's six numbers lie inside the CPU's range for one tree; 1.0873 is just above it, and f32 on the CPU
gives up to 1.0885 on the same turn.

So: noise is enough to explain the Mac's differences, and there is no sign of a loss. One pair per board cannot rule out a loss of 1 %, or something only Metal does. **To settle it, on the Mac** (eight copies of each turn with pots a few millionths apart; a loss is real
where the reduced tree is worse in 7 of 8):

```
cargo build --release -p theta-postflop --features gpu,gpu-cubecl --example cubecl_bench
results/sixteen_bit_reduced_2026-12-25/gain_pairs.sh metal_sub
```

It also gives the time to 0.3 % of the pot, which is what counts.

**The same eight copies on the RTX 4090, CUDA** (`raw/c_gain_cuda.txt`; exploitability after 100 iterations, % of the pot):

| Turn | Mean, full and reduced | Reduced worse in | Iterations to 0.3 %, full and reduced | Seconds to 0.3 %, full and reduced |
|---|---|---|---|---|
| Ks7s2c4c | 1.0372, 1.0629 (+2.7 %) | **7 of 8** | 192.5, 200.0 | 0.76, 0.69 |
| Kh9h5d2d | 0.8347, 0.8402 | 5 of 8 | 171.2, 180.0 | 0.70, 0.65 |
| Kh9h5h2h | 1.2090, 1.2136 | 5 of 8 | 267.5, 271.2 | 0.92, 0.77 |

By the rule set above (7 of 8) that is a small loss on Ks7s2c4c. Chance alone gives such a hit on one of three turns about 1 time in 10, and 17 or more of 24 worse about 3 times in 100. So a small loss on the GPU is likely, and its cause is not known. It costs up to 5 % more iterations, and
the reduced tree still reaches 0.3 % sooner on all three turns. Closed with that (2026-12-26): no more runs, and the Mac's `gain_pairs.sh` was not run.

### Commands

**Mac** (alone on the machine):

```
cargo build --release -p theta-postflop --features gpu,gpu-cubecl --example cubecl_bench
results/sixteen_bit_reduced_2026-12-25/measure.sh metal_sub
RANGES=narrow TURNS=Ks7d2c5h FLOPS=Ks7d2c results/sixteen_bit_reduced_2026-12-25/measure.sh metal_sub
THETA_METAL_TIERS=0 results/sixteen_bit_reduced_2026-12-25/measure.sh metal_sub flops
results/sixteen_bit_reduced_2026-12-25/measure.sh cc_metal
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu --lib -- 16bit sixteen_bit subtree_kernel_compiles gpu3_metal_source_compiles --nocapture
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu --lib -- gpu3_ --nocapture
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-study --features gpu --lib -- spots:: --nocapture
```

(`RANGES=narrow`: the rainbow case that changes; on both cards.) `FLOP=flop` takes a small flop where `flop_real` does not fit in full. (The `gpu3_` line: the 3-way lock tests' rows changed.)

**NVIDIA:** the same `measure.sh` with `cc_cuda` and `cc_min` after `cargo build --release -p theta-postflop --features gpu-cubecl,gpu-cubecl-cuda --example cubecl_bench`; the 16-bit tests with those features; then the
largest two-tone and monotone flops in 16 bits that fit the card (`estimate_only`, then the solve): they went to the CPU before. Run on 2026-12-26 but for the flops named above.

**The river step alone** (f32): `STORAGE=f32 measure.sh` with `BIN` from this branch and from e1a9eb1fc; compare the `reduced` columns.

### Classes in the tuning file

| Classes | What changed | Old measurements |
|---|---|---|
| `solve/2/{turn,flop}/*/{chipev,icm}/none/16bit` (and with extras) | the tree, the kernel, and the size in the class's own name: it goes by the tree the GPU solves, so a suited spot can move from large to medium or from medium to small | drop |
| `solve/2/{turn,flop}/*/{chipev,icm}/none/{f32,lowmem,compact}`; `report`, `realize` and `label` on flops | the river waits are gone on boards with suit twins; same trees, same names | the GPU may now be faster than measured; measure again when convenient |
| rivers; exact bunching; device `both`; preflop; 3-way | nothing | keep |

A tuning file that already says "gpu" for a 16-bit class goes on saying it until it is measured again.

## 4. Run

CubeCL on software Vulkan: every kernel-class, storage, bunching, cut, walk, fault, dead-river and feature-pair suite of `gpu.yml` (`THETA_GPU_TEST_SPOTS=medium`), `suit_twins_2way`; theta-study's `spots`;
the API and CLI goldens; the 3-way lock and reference tests in compensated f32; the macOS type check of theta-postflop; the subtree shader's 64 variants with and without mirrors, 16-bit rows, tiers, split sums and bunching through a
C++ compiler. Not run by then: Metal, CUDA, a real Vulkan card, double-float sums, Windows, any time that counts, the whole workspace.

**Since then:** Metal on an M3 Pro (section 3) and an RTX 4090 on CUDA and Vulkan, two sessions: what each ran, `theta tune`'s choices against timed solves and the memory a solve takes are in `results/gpu_tests_2026-12-26T0041_nvidia_geforce_rtx_4090/README.md`. **Still not run:** Windows.

## 5. After the eighth merge (saved files)

Main can open a spot as its file says since that merge; without it a reduced 16-bit file from a GPU was refused ("the other isomorphism setting"), so this branch goes on top of it.

- The estimate, the figure beside it and the memory limit count the reduced tree for a 16-bit GPU solve, the tree that is built (`a_16_bit_gpu_solve_is_built_and_counted_reduced`).
- A 16-bit file opened for a GPU no longer has to be written out in full when its solve goes on. That step remains for exact bunching and device both.
- New row, `a_reduced_16_bit_file_goes_on_to_the_bit_on_the_cpu_and_on_a_gpu`: reduced, full and dead-river trees, without bunching and with marginal, solved on the CPU and on a GPU, opened for each: the file's tree, the answers read, and ten more iterations are those
  of the same spot never closed on the same device, to the bit (24 cells on software Vulkan). 16 bits take no new nodelock on any device: the row asks that one is refused and changes nothing, before the file and after it.
- A nodelocked **f32** file does open in 16 bits where f32 does not fit the memory: the nodelocks hold, the CPU goes on with them, a GPU does not take them. `postflop_load` said nothing of it; now `storage_note` does, for every file opened in another storage than its own.
- A file saved in full (every 16-bit GPU solve before this) opens in full and goes on so.
