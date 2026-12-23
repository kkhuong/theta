# Live MC test flake: `random_runs_equal_the_working_file_0` (2026-12-23)

Status: **not reproduced, cause not proven, no code change made.** Written up for the owner (the task said to stop
rather than relax the test). Nothing here loosens a tolerance, cuts iterations or skips a case.

## Report

On the owner's Mac (M3 Pro, 11 cores), `cargo test --profile fast-test -p theta-api -p theta-preflop
--features theta-api/gpu,theta-preflop/gpu` failed `nash::live::mc::tests::random_runs_equal_the_working_file_0`
("the results differ at ...", `same`, mc_tests.rs ~168) in 2 of 2 full runs; alone it passed 3 of 3. The `live/` code is
identical on origin/main (d96a1bd8).

## What was run (Linux container, 4 cores, no GPU, no Metal; `fast-test` profile, theta-api lib)

| Run | Result |
| --- | --- |
| `_0` alone | 1 / 1 pass (42 s) |
| `_0`, 8 copies at once | 8 / 8 pass |
| shards 0-3, 12 loops at once (2 rounds each, 4 cores heavily oversubscribed) | about 70 / 70 completed runs pass; shard 2 was killed by the container's memory limit in the rest (no panic in any log) |
| `_0`, 8 copies at once, each with a different start for `rng_seed()` (the global counter behind `rng_state` in `random_run`) | 8 / 8 pass |
| shards 0-3 in one process, 4 test threads, with `eprintln` in `run_parallel`, `run_branch_parallel` | 4 / 4 pass; neither was called once |
| whole theta-api lib suite (68 tests, default test threads) | pass (286 s) |

Failure rate before any change: 0 of about 100 runs here. After: no change was made, so no after-rate.
No mutation check (nothing was fixed).

## Ruled out here

- **Thread split in `McSolver::run_parallel` (87e7730's cause).** Every sampling step the test makes sets
  `"threads": 1`, and instrumented runs of all four shards never reached `run_parallel` or `run_branch_parallel`.
  Single-thread `run` does not use `deal_batch`. So the multi-thread sum order cannot be what differs.
- **Time-based chunking.** `sample_until` is time-driven only when `ci_interval` is 0; the test always passes one with
  `target_ci`. Live and file runs both chunk by 25,000 deals or the interval.
- **`rng_seed()` order dependence.** The `rng_state` of a run comes from a process-global counter, so shard 0's inputs differ
  when other shards run first (as in a full run). Eight different starts all passed.
- **Realization flops (GPU/CPU worker timing).** `nash/realize.rs` says GPU realization is not repeatable to the bit;
  instrumented runs show the test never calls `solve_flop` or `plan_flops`.
- **Auto-tuning during the run.** `.cargo/config.toml` sets `THETA_TUNE=off` for cargo-run tests.

## Most likely cause (a hypothesis, not tested: needs the Mac)

Only the Mac run had the `gpu` features, and the failure needs them or 11 cores, neither available here. With
`THETA_TUNE=off` the `postflop.device` default is "the GPU only with exact bunching" (`theta-runtime/src/tuning.rs`,
knob `postflop.device`; `device` knob: "the CPU for every class not measured"). The test's heads-up postflop hands
(`random_hand`: `postflop` + `subtree`, and `subtree_from` in `readers_agree`) solve postflop trees. On the Mac with
`gpu` such a solve may run on the Metal kernel (f32, atomics). Live and file paths each solve separately, and a GPU solve
need not be bit-identical between two runs (the knob text promises agreement within bounds, not bits), more so under
load. If so the failure is case (b): the comparison demands bit equality of a result that is only deterministic on the
CPU path.

## What the owner can do to settle it (about two minutes on the Mac)

1. Re-run the failing command and keep the panic text: `first_difference` prints the path (`.nodes[i]...`) and both
   values. A difference inside a postflop/subtree answer points at the GPU; one in a preflop node would not.
2. Re-run it with `THETA_DEVICE=cpu` (the `postflop.device` environment override). If 0 failures in about 20 loaded runs, the
   cause is the device choice, and the fix is to make the test deterministic by pinning the CPU for the exact
   comparison, e.g. `theta_runtime::tuning::with_override("postflop.device", json!("cpu"), ...)` around the run in
   `random_runs_equal_the_working_file`, with a separate GPU-agreement check within the documented bounds. That
   changes what the test checks (bit equality only on the CPU path), which is why it needs the owner's approval; I did not
   do it unverified.
3. If it still fails on the CPU, run with `THETA_LIVE_MC_SEED` unset and capture which hand/run (`what` in the panic) it
   is, and send that.
