# GPU everywhere, phase 1: realization and label flop solves, CPU vs GPU vs both (2026-12-22)

**Status: the timings below are provisional** (a noisy machine). A quiet rerun under `bench.sh lock --quiet` (strict:
never timed noisy) is in `raw/flop_paths_quiet.txt` when the machine allows it. The accuracy section does not depend
on load.

Branch `theta-gpu-everywhere-1`. What it measures: the flop solves of the equity-realization rounds and of the
leaf-net labels, on the three paths the new device decision can choose:

- `cpu`: two CPU workers (`FLOPS_AT_ONCE`) on the realization threads (every core): how the rounds have always run;
- `workers`: the same two CPU workers plus one GPU worker taking flops from the back of the queue
  (`theta_runtime::workers`): what a GPU choice now runs in the rounds and in leafnet_data's worker 0;
- `gpu`: every flop on the GPU (Metal), one after another.

## Settings

- Command: `THETA_FLOP_REPS=3 THETA_TUNE=off scripts/bench.sh lock --quiet -- <release theta-api lib test binary>
  tune::flops::tests::measure_flop_paths --ignored --nocapture --test-threads 1` (release profile, `--features gpu`).
- A batch is 4 flops: Kh7d2c, 9s8s4d, AhJc5d, Qc6c3s. Settings are the realization defaults
  (`theta_preflop::realize::Settings::default`): the target is 2 % of the pot, or 60 iterations. Bets are the
  realization defaults. The CPU solves 16-bit suit-isomorphic games; the GPU solves f32.
- Pot 5 bb, effective stack 15 bb. **No ante**: the pot is dead money, and no blinds or antes are posted inside this
  postflop spot. Ranges: every third combo for both players (weights 1 and 0.5 alternating).
- Payoffs: `chipev` is chips. `icm` is an ICM payoff: the two players have 15 and 22 bb behind, the others 25 and
  12, and the payouts are 50/30/20.
- Runs: one warm-up per path, then 3 interleaved runs per path. The figures are medians of wall time per batch.
- Machine: Apple M3 Pro (11 cores, 18 GB) on macOS. **The machine was not quiet.** Load was 37-49 at the start and
  28 at the end, with other agents' builds and tests running. bench.sh marked the run noisy after waiting 1800 s for
  quiet. Read these numbers as a direction, not a final timing.

## Timings, provisional (raw: `raw/flop_paths.txt`)

| class | cpu | workers (CPU + GPU worker) | gpu alone | largest EV gap vs CPU (% of pot) |
|---|---|---|---|---|
| realize, chip EV | 36.2 s | 29.3 s (−19 %) | 30.1 s (−17 %) | workers 0.08, gpu 0.31 |
| realize, ICM | 27.1 s | 21.6 s (−20 %) | 40.7 s (+50 %) | workers 0.27, gpu 1.08 |
| label, ICM | 24.8 s | 20.8 s (−16 %) | 35.3 s (+42 %) | workers 0.30, gpu 1.18 |
| label, chip EV | 15.9 s | 13.7 s (−14 %) | 23.5 s (+48 %) | workers 0.08, gpu 0.31 |

- In every class the GPU worker took 1 of the 4 flops. The queue gives it a flop only while it would finish before
  the CPU workers do.
- The check-down EVs were identical on every path. They come from a separate check-down game on the CPU.
- In every class, the largest per-hand gap in postflop EV is under the 2 %-of-pot label bar.
- "realize, chip EV" and "label, chip EV" are the same work. Their CPU times (36.2 s and 15.9 s) differ only
  because of the machine's load at the time: that is the size of the noise.

## Reading

- **CPU + GPU worker beat the CPU alone by 14-20 % in all four classes.** On this machine, both the rounds and the
  labels should take `workers` once `theta tune` measures them on a quieter machine. Nothing changes until it does:
  an unmeasured class stays on the CPU.
- **The GPU alone was slower than the CPU** in three of the four classes, and only level with it for chip-EV
  realization. One flop at a time leaves most of the M3 Pro's GPU idle on trees this small. For this reason tune
  races only `cpu` and `workers`: both users of these classes run a GPU choice as one GPU worker.
- The f32 GPU's gaps of about 1.1 % of the pot under ICM are within the 2 % label bar; see the accuracy section for
  the one-step spread rule.

## Accuracy: CPU vs GPU at the 2 %, 0.5 % and 0.05 % targets (raw: `raw/gaps_target_*.txt`)

One run per path (`THETA_FLOP_REPS=0`), the same 4 flops, spots and ranges as above. "Spread" is the CPU's own
one-step spread: each flop solved again on the CPU for exactly one iteration more than it stopped at, and the largest
per-hand postflop EV change (% of the pot). "Gap" is the largest per-hand postflop EV difference from the CPU over
the 4 flops (% of the pot). Check-down EVs were identical everywhere.

| target (max it) | class | CPU iterations | CPU one-step spread | GPU alone gap | CPU + GPU worker gap |
|---|---|---|---|---|---|
| 2 % (60) | realize / label chip EV | 40 each | 3.02 % | 0.31 % | 0.08 % |
| 2 % (60) | realize / label ICM | 60 each (cap) | 3.57 % | 1.08 % | 0.27 % |
| 0.5 % (400) | realize chip EV | 80-100 | 0.92 % | 0.12 % | 0.03 % |
| 0.5 % (400) | label chip EV | 80-100 | 0.92 % | 0.16 % | 0.02 % |
| 0.5 % (400) | label ICM | 80-140 | 1.04 % | 0.20 % | 0.20 % |
| 0.5 % (400) | realize ICM | 80-140 | 1.04 % | 0.48 % | 0.23 % |
| 0.05 % (2000) | label ICM | 240-560 | **0.092 %** | **0.115 % (fails)** | 0.029 % |
| 0.05 % (2000) | label chip EV | 220-720 | **0.080 %** | **0.098 % (fails)** | 0.008 % |

- At the rounds' 2 % and at 0.5 %, every GPU answer is well inside the CPU's own one-step spread.
- **At 0.05 %, the GPU alone fails the rule for both label classes**: ICM 0.115 % against a spread of 0.092 %, and
  chip EV 0.098 % against 0.080 %. The GPU also stops at a different iteration on some flops (640 against 500 on
  Kh7d2c, 600 against 720). The GPU worker
  passed only because the flop it took happened to be close. tune therefore now judges a GPU choice on a batch with
  **every** flop on the GPU, so it cannot pass by which flops the worker took.
- Flop classes carry their target (`+target=2`). A tune measurement at 2 % never puts 0.05 % labels on the GPU:
  they stay on the CPU until they are measured at their own target and pass.
- In this run the GPU alone was much faster at 0.05 %. ICM: 270 s, against 634 s on the CPU and 429 s with the GPU
  worker. Chip EV: 200 s, against 435 s on the CPU and 207 s with the GPU worker. These are one noisy run each. At high accuracy the GPU's per-iteration speed outweighs its fixed costs.
  Whether f32 can meet the spread there is the open question; candidates are f32 accumulation fixes or more
  iterations on the GPU.
