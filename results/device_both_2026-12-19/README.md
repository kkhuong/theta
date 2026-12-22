# Device both: the CPU and the GPU together (2026-12-19, slot c)

Decided 2026-12-19: add a `both` mode that uses the GPU and the CPU together; after tuning, `auto` can be CPU only, GPU
only or both, whichever is most efficient. theta must never be slower: auto picks only measured winners.

**Ante structure**: none; every spot starts postflop, the pot dead money at the root.

## What is in theta (branch theta-device-both)

- `device` cpu | gpu | both | auto on `postflop_solve` (with `gpu_share`) and `postflop_report`; the CLI's
  `theta postflop solve --device`. Refusals fall back with the reason (`run.device_note`, `run_device.why`).
- `postflop_report` both: a GPU worker solving whole flops beside the CPU worker (theta-study `postflop::batch_plan`).
- Tuning file format 2: `postflop.device` cpu / gpu / `{"both": share}` per class (both measured only when it runs),
  `batch.device` (a 4-flop report with and without the GPU worker).
- One solve split between the CPU and the GPU (`postflop_solve` both) waits on slot a's split engine.

## Batch both: a flop report with and without a GPU worker (night window, quiet machine)

`report.sh` under `scripts/bench.sh lock --quiet` (lock 22:25, quiet at load 2.67), binary built from
theta-device-both-wire at 21:07 (`--features gpu`, Metal), each run a fresh process, `THETA_CACHE=off THETA_TUNE=off`.
Spot: BB defend vs BTN open (theta tune's ranges), pot 1000, 4000 behind, standard report sizes (flop b33 b75, turn and
river b75, no raises), report accuracy 1.5 % of the pot with the settled-root check on, six flops (Kh7d2c, 9s8s4d,
AhJc5d, Qc6c3s, Td9h2s, 7c7d3h). **No ante** (postflop root, the pot dead money). Raw: `raw/report`, `raw/gpu_threads_*`.

| run | report seconds (3 repeats, alternating) | median | flops on the GPU |
|---|---|---|---|
| CPU worker alone (11 threads) | 169.9, 169.8, 184.1 | **169.9** | 0 |
| with a GPU worker (CPU 9 threads, GPU 2) | 189.1, 187.9, 204.4 | **189.1 (11 % slower)** | 1 of 6 |
| GPU worker with 1 thread (CPU 10) | 181.0 vs CPU 171.1 (1 run each) | | 1 |
| GPU worker with 4 threads (CPU 7) | 195.2 vs CPU 176.5 (1 run each) | | 2 |

**Not faster: auto keeps the CPU worker alone** (`batch.device` is measured by theta tune and stays `cpu`; `device:
"both"` on a report stays available and runs what it says). Why: on these flop trees the GPU (Metal's breadth-first
kernel: flops are not on the subtree kernel) took 104-111 s for 7c7d3h, which the CPU solves in 22 s, and needed 333
iterations against 283; meanwhile the CPU worker's flops slowed by 10-60 % (Kh7d2c 40 -> 56-64 s), the two sharing
memory bandwidth. The tail rule (the GPU takes a flop only while the CPU worker would not finish the rest first) cannot
help when the GPU's first flop alone outlasts the CPU's whole queue.

Answers: every CPU row of the both report is the same bits as the CPU-only report's (9 vs 11 threads); the GPU row
agrees within the bound (7c7d3h OOP EV 401.4165 vs 401.4167, exploitability 0.078 vs 0.086 % of the pot); every flop
settled. Memory: CPU tree 1193 MB + GPU tree 1789 MB against a limit of 4650 MB (each worker's `memory_mb` leaves the
other's tree room).

## theta tune's device table

In results/tune_any_machine_2026-12-19 (the default profile on a quiet machine: every class's choice, margin, each
path's median and noise, the holdout regret). Raw tune documents here: `raw/tune` (first night run, its device
measurements cut short by the old shared budget), `raw/tune_thorough`, `raw/tune2` (the full default profile).
