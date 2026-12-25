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
index). That gives the code the CPU gives (`Game::tie_suit_twins`), with no wait and no memory more than any reduced tree takes.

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
| `sixteen_bit_codes_are_the_cpus`: from the CPU's rows after 1 and 6 iterations, the kernel's next iteration gives the CPU's codes; the same CPU iteration without its tie is the control | - |
| `*_16bit_rounding_at_the_second_twin_is_caught`: a planted table that names the second twin | - |
| `*_16bit_twins_that_come_back_apart_are_an_error`: a planted table that names no twin | failed: no check |
| `a_16_bit_tree_stays_reduced_for_every_kernel`: rows with twins apart get tied, others are not touched | failed |
| `a_plan_with_an_index_out_of_range_is_refused`: a first twin that is no hand | failed |
| `suit_twins_2way`, GPU part: 16 bits with regrets rounded at random too, the answer written out on the full tree | not run before; it asks that the tree is still reduced |
| `a_16_bit_gpu_solve_is_built_and_counted_reduced` (theta-study) | not run before; its twin asked for the full tree |

Codes of the strategy sums at flop and turn decisions that are not the CPU's (CubeCL on software Vulkan, both walks alike):

| Board | Iteration | Codes | Kernel | CPU without its tie |
|---|---|---|---|---|
| Kh9h5d2d | 2 | 2,930 | 0.000 % | 4.164 % |
| | 7 | | 0.000 % | 9.761 % |
| KsKd5h | 2 | 40,432 | 0.000 % | 0.124 % |
| | 7 | | 0.000 % | 7.731 % |
| Qh7h5h | 2 | 28,704 | 0.000 % | 0.321 % |
| | 7 | | 0.000 % | 16.984 % |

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

## 3. To measure before it lands

**The bar:** faster and smaller than the full tree on two-tone, paired and monotone flops, no slower on rainbow. A class that gets slower or bigger keeps the full tree (one condition, in
`prepare_full` and in theta-study's `gpu_solves_reduced`). **No time has been measured yet.** `measure.sh` compares both trees in one build (`ISO=0`: the full one) and runs the full one twice
per round, for the noise.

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
largest two-tone and monotone flops in 16 bits that fit the card (`estimate_only`, then the solve): they went to the CPU before.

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
C++ compiler. **Not run:** Metal, CUDA, a real Vulkan card, double-float sums, Windows, any time that counts, the whole workspace.

## 5. What meets the eighth merge (theta-merge-20261225-8)

- `theta-study/src/spots.rs`: that branch moved the block with `gpu_reduced` and `sixteen_gpu` into `choose()`. Text conflict: keep its place, take these two statements from here.
- The case of an opened save there (`a.opened`, "the GPU needs the saved tree written out in full") then no longer applies to 16 bits by itself: `gpu_reduced` is true.
- `subtree_plan.rs`: its lines in the list above `prepare_full` go, with the list. `gpu_solves_reduced` has one argument less.
- `round_trip_tests.rs` meets reduced 16-bit files from a GPU. A file saved in full (every 16-bit GPU solve so far) opens in full, as its `isomorphic` says.
