# The dead-river GPU test on f32 terminal sums (2026-12-23)

Branch `theta-dead-rivers-test-bars-1223`, on `theta-cloud-dead-rivers-default-1223`. Tests only; no engine code. No ante (postflop spots).

`gpu_dead_rivers_tests` failed on Vulkan (an A40 and lavapipe): CubeCL's strategy was about 5 frequency points from the CPU's.

- **Not the merge**: merged and unmerged solves print the same digits.
- **Not random f32 drift either**: turn Ks7d2c4h, 60 iterations, gap to the CPU:

| run | frequency gap (points) |
|---|---|
| CPU, range weights nudged by 2^-20 to 2^-23 | 0.004 to 0.09 |
| CPU f64 reference walk | 0.10 |
| CubeCL on lavapipe | 5.42 |
| CPU with its showdown sums rounded to f32 | 5.92 |

- **Cause**: where the device's compiler breaks double-float arithmetic (`df_refusal`), CubeCL falls back to f32 terminal sums. From
  iteration 2, QQ on some rivers has regrets of about 1e-6 where the CPU has exactly 0, regret matching makes a pure
  strategy of it, and the solve settles on another equilibrium of the same quality (2,000 iterations: exploitability
  0.0255 on both, frequencies 6.4 points apart). The A40 fails the same probe, so the same cause is likely there; not run.

## The change

- Kernels with split sums (Metal, CUDA) keep the strict 1.0-point bar.
- Kernels on f32 sums are held to exploitability and EVs at 60 iterations (0.2 % of the pot) and at 400 (exploitability at most 1.5x the
  CPU's + 0.005 % of the pot, EVs within 0.005 %).
- The last-iterate check averages exploitability over stops at 280 to 320 iterations on every kernel: one stop swings with one
  bit of rounding (290 iterations: the CPU 4.80, the CPU nudged by 2^-22 11.51).

## Checks

- lavapipe: passes on the turn and the flop (558 s on 4 shared cores; `raw/lavapipe_run.txt`). The flop would also pass the strict bar (0.656).
- Owed: independent review; one CUDA and one NVIDIA Vulkan run; Metal on the Mac, where the strict bar must hold:
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests`
