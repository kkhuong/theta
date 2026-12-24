# Flop reports against a player model, shared between the CPU and the GPU (2026-12-24)

Branch `theta-report-locked-gpu`, from main 1a9d00d8. Approved by the owner on 2026-12-24.

`postflop_report` with a `villain_model` and `device: "both"` was refused with "a villain_model locks every flop, and
locked solves run on the CPU". That was out of date: 2-player nodelocked solves run on the GPU since 2026-12-21
(`results/gpu_parity_2026-12-21`). The flops are now shared like any other report's.

**No speed claim.** Nothing here was timed: this machine has no GPU, only Mesa's lavapipe, a Vulkan driver that runs on
the CPU. `auto` is unchanged. The timing owed is under "Owed on the Mac".

**Where it matters.** Every machine with a GPU Theta uses: a Mac (Metal), and Linux or Windows with a CubeCL build
(`gpu-cubecl`, `gpu-cubecl-cuda`). Sharing a *report* gives each worker whole flops, so it needs no shared memory and is not
Metal only. What is Metal only is the other `both`, one `postflop_solve` split between the CPU and the GPU; that one still
refuses nodelocks. Only an explicit `device: "both"` changes: the app's report and Sims screens use `auto`.

## What changed

- **Shared under `both`**, both solves of a flop on its worker's device: the flop's own, then the one against the model.
- **The GPU worker's second solve is now required to run on the GPU, under the report's control.** Lifting the refusal alone
  would have been wrong: that solve ran outside both, so a cancel did not reach it on the GPU worker's thread, and a GPU
  that failed there was replaced by a CPU solve on the worker's two threads. Now a refusal or a failure hands the flop to the
  CPU worker, which solves it from the start.
- **A cancel during the solve against the model drops that flop.** Before, on the CPU too, the half-solved answer was kept
  as a finished row.
- **Memory**: the plan counts the model's locks in each worker's game and the lock list the GPU run is given
  (`estimate::model_lock_bytes`; `run_device.memory.model_locks_mb`), on the full tree. The solve against the model reuses
  the game; its GPU buffers replace the first solve's.
- Each row's `villain_model.solved_again` says where the answer to the model ran: `device`, `iterations`,
  `exploitability_pct`, `exact_best_response`, `note`. (A row's `exploitability_pct` and `iterations` are the first solve's,
  as before.) The progress says "vs the model", and each of the two solves counts as half of the flop.
- Test hook: `theta_runtime::workers::run` passes a GPU failure injected on the caller's thread to its GPU worker.

## Every place that said nodelocked solves run on the CPU

| Place | Then | Now |
|---|---|---|
| `theta-study/src/postflop.rs` `batch_plan` (message and doc) | refuses every `villain_model` | out of date, lifted |
| `postflop_report`'s `device` description, `docs/operations.md`, `docs/USAGE.md` §9 | "no villain_model" | out of date, corrected: only trust below 1 |
| `docs/ROADMAP.md` GPU parity item 1 | "today they re-solve on the CPU" | out of date, marked done |
| `theta-postflop/README.md`, `gpu.rs` (module doc, `GpuSolver::new`) | "no locks" | out of date, corrected |
| `gpu_split.rs` module doc | the subtree kernel refuses locks | wrong reason (the split does, not the kernel), corrected |
| `gpu_split.rs` `split_refusal` / `SplitRun::new`, `spots/device.rs` `start`: one solve on `both` | nodelocks refused | still true |
| `spots/device.rs` `start`: `auto` keeps a nodelocked solve on the CPU; `docs/USAGE.md` | not measured | still true (but see "Found, not changed") |
| 16-bit storage with nodelocks (`subtree_plan`, `gpu.rs`, `docs/USAGE.md`, `docs/PLATFORMS.md`) | refused, on the CPU too | still true |
| 8-bit river rows of the compact storage | cannot be nodelocked | still true |
| `as_model.rs`: trust below 1 | solved on the CPU | still true: no GPU kernel runs the trusted-read game |
| `gpu_multiway*.rs`, `docs/design/gpu_multiway_2026-12-21.md`, `postflop_solve_multiway`'s description: 3-way nodelocks | CPU | still true on main; `theta-3way-nodelocks` changes it |

## What is still not shared

- **Trust below 1**: refused up front, with that reason.
- **`auto` where `theta tune` (or `THETA_BATCH_DEVICE=both`) picked both**: it measured plain reports only, so with a model it
  stays on the CPU worker, as before, and says why.
- **Storage other than f32, one flop, under four threads, trees that do not fit twice**: as for any report.
- **A model that fixes every decision is shared**, which differs from the task's wording (it listed this case with the ones to
  keep on the CPU). Its answer is one CPU walk without iterations, and the row says so. But the flop's own solve comes first,
  has all of the iterations and runs on the GPU. Whether a model fixes everything is also only known once the tree is
  built. To refuse it instead, one would have to build the first flop's tree in the plan.

## Tests

`crates/theta-api/tests/report_model_device.rs` (needs a GPU build; `THETA_GPU_TEST=1` makes a missing GPU a failure). Pot 100,
stacks 100, **no ante** (the pot is dead money), IP bets 60 % of the time when nobody has.

(In progress: the test figures, the memory check and the Mac commands follow.)
