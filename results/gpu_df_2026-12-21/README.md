# Split terminal sums on the GPU (2026-12-21)

Every GPU terminal kernel now has them: Metal breadth-first (`term_ps`), Metal subtree, and CubeCL (Metal, CUDA,
Vulkan) when the split rows fit its workgroup memory. A range too wide for them keeps f32 and says so (`sums_note`):
on CubeCL-Metal (32 KB) that is about 800 hands and over, because CubeCL's own rows share the 32 KB. Exact bunching
keeps f32 (its terminals have no split sums). The root guard of results/gpu_parity_2026-12-21 (a hand with under
0.1 % of the opponent's range compatible goes to the CPU) is still on.

**Method.** Metal's prefix-sum instruction takes f32 only. Each mass is split at a power of two above the terminal's
total mass into a high part, whose f32 sums and card-removal differences are exact, and a small low part (the
extraction of Rump, Ogita & Oishi's AccSum, 2008). `term_ps` is compiled with fast math off. `THETA_GPU_SUMS=f32`
gives the old sums.

**Ante structure**: none; the pot is dead money at the root.

**Reproduce**: `cargo test --profile fast-test -p theta-postflop --features gpu --lib gpu_lock_tests::f32_sums --
--ignored --nocapture` (M3 Pro; raw/f32_sums_split_bf.txt). Rivers 200 iterations, the turn 100, one run each.

## Per-hand EV gap to the CPU's solve

Largest over OOP's hands, % of the pot. "Control" is the CPU against itself with every other root weight of both
players 1 or 16 f32 steps lower. "f32 before" is results/gpu_parity_2026-12-21's table (breadth-first).

| spot | f32 before | split sums | control, 1 step | control, 16 steps | subtree kernel (still f32) |
|---|---|---|---|---|---|
| river, t = 1e-3 | 1.6 | 3.3e-5 | 4.8e-5 | 5.2e-5 | 7.0e-5 |
| river, t = 1e-5 | 2.2 | 9.8e-5 | 1.3e-4 | 1.8e-4 | 1.1e-3 |
| river, t = 2^-26 | 5.0 | 2.3e-3 | 1.3e-3 | 4.0e-4 | 4.9 |
| turn Ks7d2c5h, normal ranges | 0.050 | 0.073 | 0.068 | 0.045 | 0.052 |

- **Stress rivers**: at 1e-3 and 1e-5 the split sums are under the controls; at 2^-26 under twice the larger one.
- **Turn**: the split sums do not shrink the gap, and the CPU moves about as far from itself. Exploitability: CPU
  0.1183 %, controls 0.1216 % and 0.1196 %, GPU 0.1223 % (split) and 0.1175 % (subtree). Largest root strategy gap:
  controls 0.006 and 0.007, GPU 0.006 and 0.009. Sensitivity to the last bit is enough to explain the gap.
- **Limits**: one turn, two controls. The breadth-first gap is slightly above both controls. A GPU error smaller than
  about 0.07 % of the pot per hand would not show here, and nothing here speaks for other spots.

## Acceptance: a tiny compatible mass inside the tree (2026-12-22)

The audit's case (theta-audit-gpu-metal): river Ks7d2c5h9s, wide ranges, OOP's root nodelocked so that hands holding
As bet and others almost never do. At r:0:b50, IP's hands holding As then face a range that is almost all blocked,
which the root guard does not see. `cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl-metal
--lib -- --ignored --nocapture df_interior_tiny_compatible_mass`, again with `THETA_GPU_SUMS=f32`; M3 Pro;
raw/accept_interior_2026-12-22.txt.

| kernel | sums | one iteration: regret noise, As hands / others (of the row) | 300 iterations: strategy gap at r:0:b50, As hands (points) |
|---|---|---|---|
| Metal breadth-first | f32 | 1.6e-3 / 4.5e-7 | 0.164 |
| Metal breadth-first | split | 2.2e-7 / 1.7e-7 | 0.000 |
| Metal subtree | f32 | 2.9e-3 / 4.5e-7 | 0.001 |
| Metal subtree | split | 2.4e-7 / 1.1e-7 | 0.000 |
| CubeCL-Metal | f32 (880 hands: the split rows do not fit) | 1.1e-2 / 1.2e-6 | 0.626 |

Root EV and exploitability (0.0086 % of the pot) match the CPU in every row: the error is in the strategy of hands
that rarely reach the node, which is what a leaf net would learn from.

- **Metal: fixed.** Split sums bring the As hands down to the others' noise and the whole-solve gap to 0.
- **CubeCL on a 32 KB device: not fixed for wide ranges.** It falls back to f32 and is worse than Metal's f32. CUDA
  devices have 48 KB or more, where 880 hands fit (39,568 bytes); not run on CUDA yet. Until it is, labels from
  CubeCL on Apple silicon with over about 800 hands should come from Metal or the CPU.

## Cost: split against f32 sums (2026-12-22)

Metal, M3 Pro, `gpu_bench` (release), GPU only, 200 iterations, three runs each, ms per iteration. The Mac was busy
(load 19-46, BENCH_ANYTIME): the river rows move by 2x between runs and decide nothing. The turn rows agree within 3 %.
raw/timing_split_vs_f32_2026-12-22.txt.

| spot | kernel | split | f32 | cost |
|---|---|---|---|---|
| turn Kh7d2c5s | breadth-first | 2.37-2.46 | 2.07-2.11 | +15 % |
| turn Kh7d2c5s | subtree | 3.50-3.54 | 2.98-3.03 | +17 % |
| river, river_wide | both | 0.07-0.26 | 0.07-0.23 | noise |

On wide ranges, the subtree kernel caches fewer nodes with split sums (river_wide: 19 instead of 299), because both
halves take workgroup memory. For training labels, about 16 % more GPU time per iteration on the turn is the price of
sums that do not cancel. Rerun the rivers on a quiet Mac.
