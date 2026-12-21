# Split terminal sums on the GPU (2026-12-21)

Work in progress: only the Metal breadth-first kernel's `term_ps` has them. **Not measured yet: their cost.** The guard
of results/gpu_parity_2026-12-21 (a hand with under 0.1 % of the opponent's range compatible goes to the CPU) stays on
until every kernel has them.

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
