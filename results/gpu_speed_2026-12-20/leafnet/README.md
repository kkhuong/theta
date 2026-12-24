# Leaf-net data on the GPU (item 2 of results/gpu_speed_2026-12-20; branch theta-gpu-leafnet)

`leafnet_data` with `LEAFNET_DEVICE=gpu` solves each spot's flop on the Mac's GPU (`theta_postflop::realize::
FlopDevice::Gpu`: `device: "gpu"`'s kernel through `gpu_kernel::GpuRun`, f32 storage with strategy sums, DCFR) instead
of the CPU's 16-bit kernel. The same tree (flop 33 %, turn 75 %, river check / all-in), the same stopping rule (2 % of
the pot or 60 iterations, checked every 20 on the CPU), the same payoffs (chips, ICM, FGS curve) and the same spot draw
(the spot number decides the spot). The check-down game stays on the CPU. Lines gain `"device"`.

**Ante structure**: every spot posts a BB ante of 1bb first, from the stack (blinds 0.5 / 1, in position on the
button, out of position in the big blind); the pot is 10bb at the flop.

**A spot the GPU refuses is solved on the CPU**, never left out: leaving it out would keep exactly the spots one device
cannot solve out of the GPU data. The line then says `"device": "cpu"` with the reason in `"gpu_refused"`, and the run's
last line counts them. Before 2026-12-21 such a spot was printed and skipped; no data was made that way (the 30 spots
below are complete, and no production run used the GPU).

## Labels: GPU vs CPU (`label_check.sh`, `compare.py`; raw/)

30 spots (spot numbers 9,900,000-9,900,014, outside every production range), 15 FGS and 15 ICM, each solved by the
CPU (16-bit, one thread) and the GPU, compared class by class (the label: postflop minus check-down value, % of the pot,
weighted by the class's weight on the board). Build: fast-test profile (release optimisation, debug assertions on).

| | worst | bar |
|---|---|---|
| range-level label difference (weighted mean delta, per player) | 1.61 % pot | 2 % pot |
| weighted mean class difference | 1.89 % pot | 2 % pot |

**PASS.** 26 of 30 spots differ by under 0.3 % pot (range level). The largest gaps are where one side stopped less
converged: spot 9,900,011 (SPR 13.7) the CPU stopped at 1.72 % / 1.95 % pot exploitability, the GPU at 0.97 / 1.02 %;
spot 9,900,013 ICM, CPU 1.65 vs GPU 0.77 %. Each answer is within its own 2 % target; the difference is the solves'
own error, not a GPU bias (the signs vary). Test `realize::tests::gpu_flop_solve_matches_the_cpu` (chips and ICM,
7c7dAh and Kh9h5d: every hand within 2 % of the pot) guards it.

The seconds in raw/compare.txt are indicative only: the machine ran the night data run (8-10 workers) and builds, the
CPU side waited on swap growth at times.

## Throughput (pending: morning of 2026-12-21)

`throughput.sh` (release build, under `scripts/bench.sh lock --quiet`, after the night run's training): spots per hour
of one GPU worker alone, 8 CPU workers alone, 8 CPU + 1 GPU and 8 CPU + 2 GPU, 20 minutes each, the same spot numbers
in every configuration. The GPU worker ships only if the total rises.

## mac_data.sh

GPU workers (`GPU_WORKERS`, default 1): opt-in in every mode (GPU=1) until the throughput run shows a gain, their
own spot numbers whatever the mode (FGS 9,200,000, ICM 9,500,000; never 9,000,000-9,099,999, the accuracy test spots; worker k FGS when even, ICM when odd) and files
(`mac_data/data_{fgs,icm}_gpu_w*.jsonl`), so they never repeat a CPU worker's spot; a binary without `--features gpu`
(`GPU_BIN`, default `BIN`) stops at once instead of skipping spots.
