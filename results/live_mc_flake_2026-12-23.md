# Live MC test flake: `random_runs_equal_the_working_file_0` (2026-12-23)

Status: **not reproduced, cause not proven, no code change made.** Written up
rather than relaxing the test. Nothing here loosens a tolerance, cuts iterations or skips a case.

## Report

On a Mac (M3 Pro, 11 cores), `cargo test --profile fast-test -p theta-api -p theta-preflop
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

## The GPU does not explain it

An earlier version of this note guessed that postflop solves on the Metal kernel differ between two runs. The code rules that
out: the Monte Carlo engine has no GPU path (`crates/theta-api/src/nash/live/mc.rs` and `montecarlo.rs` name no device; the
device choice in `nash.rs` belongs to the enumerated engine), the test's `postflop` and `subtree` hands are preflop-engine
calculations with card abstractions, and the only GPU user near them, realization flops (`nash/realize.rs`), is never called
by this test (see above). The cause is **unknown**. What only the Mac run had: 11 cores, an arm64 build, and the `gpu`
features compiled in.

## What would settle it (on the Mac)

1. Run the failing command at least twice and keep the whole panic text: `first_difference` prints the path
   (`.nodes[i]...`) and both values, and `what` names the hand's index and the run's arguments.
2. Replay that hand alone. The `rng_state` of earlier runs comes from a counter all shards share and is not printed, so the
   panic text may not be enough: print every run's arguments first. A failure that then repeats is a real difference between
   the live and the file path; one that needs the full suite running points at state shared between tests.
3. Run it without the `gpu` features too. `THETA_DEVICE=cpu` is not expected to change anything.

## Independent review (2026-12-23)

Reviewed at 66d67e32e by a session that did not write it. Found: the most likely cause given was wrong (section "The GPU
does not explain it" replaces it) and the steps built on it would not have tested the failure (replaced). Write-up only, no code.
`theta-cloud-small-fixes-1223` reached the same conclusion on its own and makes the test name the CPU as a safeguard.
