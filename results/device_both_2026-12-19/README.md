# Device both: the CPU and the GPU together (2026-12-19, slot c)

Kevin 2026-12-19: "Add a both mode: use both the GPU and CPU. When tuning, auto could be CPU only, GPU only, or both,
depending on which is most efficient." theta must never be slower: auto picks only measured winners.

**Ante structure**: none; every spot starts postflop, the pot dead money at the root.

## What is in theta (branch theta-device-both)

- `device` cpu | gpu | both | auto on `postflop_solve` (with `gpu_share`) and `postflop_report`; the CLI's
  `theta postflop solve --device`. Refusals fall back with the reason (`run.device_note`, `run_device.why`).
- `postflop_report` both: a GPU worker solving whole flops beside the CPU worker (theta-study `postflop::batch_plan`).
- Tuning file format 2: `postflop.device` cpu / gpu / `{"both": share}` per class (both measured only when it runs),
  `batch.device` (a 4-flop report with and without the GPU worker).
- One solve split between the CPU and the GPU (`postflop_solve` both) waits on slot a's split engine.

## Measurements

Pending: the night window (22:00-08:00) on a quiet machine, `night.sh THETA_BIN` (`report.sh`: a 6-flop report at
report accuracy 1.5 % of the pot with the settled-root check on, standard sizes, CPU worker alone vs with a GPU worker,
3 repeats alternating; the GPU worker's threads 1 / 2 / 4; `theta tune` into its own tuning file). Results go in `raw/`
and this README.
