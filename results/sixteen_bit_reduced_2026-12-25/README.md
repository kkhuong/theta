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
