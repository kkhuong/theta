# The GPU merge on an RTX 4090 (CUDA), 2026-12-25

`scripts/gpu-cloud/gpu_tests_session.sh` on the commit in machine.txt, then by hand the API test files its first failure had left out.

| Suite | Result |
|---|---|
| theta-postflop, GPU filters | 100 passed |
| theta-preflop, GPU filters | 74 passed |
| theta-api, nine GPU files | all pass after two corrections of tests; no solver change |

The two tests:

- `gpu::multiway_device` took a 3-way solve on the GPU for possible on Macs only. It now asks for the CPU's EVs from CubeCL too.
- `gpu_multiway_payoffs::tournament_payoffs_with_bunching_are_never_solved_without_the_weights` compared after 50 iterations, where a plain
  knockout was $0.029 from the CPU. raw/knockout_by_iterations.txt: up to 20 iterations the GPU is within 0.00001; between 30 and 100 the spot is unsettled and
  the CPU's own EVs move by 0.001 to 0.038 when the bounty moves by 1e-7 to 1e-5; at 300 all are within 0.0024, at 1000 within 0.0004.
  The test compares at 10 iterations now, within 0.001 (measured: 0.00000 under all seven valuations; without the weights 0.016 to 0.073).

The storage barrier at the end of the 8-bit and 16-bit encoders (raw/timings_barrier.txt, medians of three, ms an iteration, before and after):
turn 16-bit 0.516 and 0.521, turn compact 0.520 and 0.524; flop 16-bit 9.75 and 9.72, compact 9.66 and 9.80. About 1 %.

No ante in the timed spots.
