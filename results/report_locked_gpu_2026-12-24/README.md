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

| Test | What it holds |
|---|---|
| `a_shared_report_gives_the_cpus_and_the_gpus_figures` | 4 flops, accuracy 0.3 %, a model that leaves decisions free: CPU, GPU and shared agree; order, weights and groups the same; the CPU worker's rows equal the CPU report's bit for bit |
| `a_flop_the_gpu_refuses_goes_back_to_the_cpu_worker` | a mixed batch (the kernel's tiny-mass guard refuses two of three flops) |
| `a_gpu_that_fails_midway_hands_the_flop_back` | a failure in the flop's own solve and in the one against the model (an error, silence, a failed copy back): the rows are the CPU's bit for bit |
| `a_cancel_reaches_the_solve_against_the_model_on_the_gpu_worker` | no half-solved row, the rest whole and in order |
| `a_model_that_fixes_every_decision_is_shared_...`, `a_partly_trusted_model_is_not_shared` | the two special cases |

Also `which_model_reports_are_shared` (theta-study) and `model_lock_bytes_bound_the_locks` (theta-postflop: never under what the
locks hold, and under 1.5x on a flop).

**Agreement** (lavapipe, CubeCL with f32 sums; EV in % of the pot, `raw/agreement_lavapipe.txt`). The bound is the sum of the
exploitabilities of all four solves plus 0.2.

| Flop | OOP EV, CPU | OOP EV, GPU | Gap | Bound |
|---|---|---|---|---|
| Kh7d2c | 51.164 | 51.232 | 0.068 | 1.195 |
| 9s8s4d | 50.510 | 50.512 | 0.001 | 1.010 |
| AhJc5d | 48.999 | 48.873 | 0.125 | 1.179 |
| QsQd6h | 81.861 | 81.864 | 0.003 | 1.030 |

**The tests can fail** (`raw/mutations.txt`): without the required device on the second solve, without the cancel check, and
without the report's control on it, the matching test fails each time.

**Suites** (Linux x86_64, `fast-test`; `raw/suites.txt`): theta-postflop 250, theta-api 386, theta-study 92, theta-cli 10, theta-runtime 70,
all pass. In `raw/suites.txt`, theta-runtime's first run has one failure: its SIGHUP test, under `nohup`, which ignores that signal;
rerun without it, all pass. With `gpu-cubecl` on lavapipe: theta-study, theta-runtime and theta-postflop's estimate, nodelock,
fault, kernel and plan tests pass. theta-api's `device` had one failure that is not this change's: `a_gpu_left_unused_is_loud` counted a software
GPU as one left unused, which the code never does. Its condition is fixed here.

**Goldens**: `postflop_report` gains `solved_again` (7 lines, nothing else), `ops_json` the two descriptions.

## Memory, planned and measured

Peak resident memory of one process, `raw/memory`; on lavapipe the GPU's memory is in it. Pot 1000, 4000 behind, no ante, standard
report sizes, narrow ranges (`raw/memory/est.args.json`), 10 iterations a solve. MB.

| Run | Planned | Measured |
|---|---|---|
| shared, 3 flops, with a model | 517 + 1,378 = 1,895 | 1,798 |
| shared, 3 flops, no model | 400 + 601 = 1,001 | 1,055 |
| one flop on the GPU, no model | 601 | 939 |
| one flop on the GPU, with a model | 1,378 | 1,703 |
| what the model adds on the GPU | 778 | 764 |

The planned figures with a model are worked out for the constant as it is now: the runs were made with the first version (`raw/memory/est.json`: 557
for the last row, 1,675 for the first), where the spare capacity of the lists that grow on the host was missing. Metal's figure is
by reading the code, not measured. The plain GPU estimate (1.5x the full tree, Metal's factor) is low on CubeCL, which copies the rows:
fixed in the review below for `device: "both"`, so the "Planned" column above is the plan before that.

## Found, not changed

- **`auto` and player models**: `spots/device.rs` keeps a nodelocked solve on the CPU under `auto` by looking at the user's own
  nodelocks only. A model's locks are not among them, so where `auto` chose the GPU for a spot, the solve against a model runs there
  too, and its time is recorded for `auto` as an unlocked solve's. Fixing it changes what `auto` picks: the owner's call.
- A flop the memory limit puts in 16-bit storage cannot take a model at all ("turn compression off before locking").
- `estimate_only` counts neither the locks nor the second solve, in time or in memory.
- The first flop stands for all in the memory plan, as for any report.

## Not checked

- Metal: nothing here ran on it. The memory plan's Metal constant is unmeasured.
- NVIDIA, AMD and Windows: only lavapipe. lavapipe could not hold the full-range report tree (`report.sh`'s spot): its GPU solve failed
  for want of memory and the flop was solved on the CPU, as meant.
- The new tests are not in the public CI's GPU job, which runs no theta-api tests on CubeCL; they take about 4 minutes on lavapipe.
- The app's screens: they use `auto`, so nothing changes there.

## Owed on the Mac

Correctness (a missing GPU is a failure, not a skip):

```
cd theta && export THETA_GPU_TEST=1
cargo test --profile fast-test -p theta-api --features gpu --test report_model_device --test device --test gpu -- --nocapture --test-threads 1
THETA_GPU_KERNEL=metal-subtree cargo test --profile fast-test -p theta-api --features gpu --test report_model_device -- --nocapture --test-threads 1
cargo test --profile fast-test -p theta-postflop --features gpu --lib -- estimate gpu_lock_tests gpu_fault_tests
```

Expect every test to pass and none to print "skipped". Save the logs in `raw/mac/`.

Before and after, on a quiet machine in the night window. `cpu` is what every report against a model ran as before; `both` is the change:

```
cargo build --release -p theta-cli --features gpu
scripts/bench.sh lock --quiet -- results/report_locked_gpu_2026-12-24/report.sh ${CARGO_TARGET_DIR:-target}/release/theta results/report_locked_gpu_2026-12-24/raw/mac_timing 3
```

Compare the medians per model in `raw/mac_timing/runs.txt` (total seconds, flops by device), and the peak memory in the `.time` files with
`run_device.memory`. Letting `auto` share these reports needs that measurement and the owner's go.

## Trial merge with the READY branches

All nine of HANDOFF.md's list of 2026-12-24 (up to `theta-autosize-complete` 97d247de0), in its order, on this branch. Eight merge without a
conflict. The ninth conflicts in one file, `crates/theta-cli/tests/golden/ops_json.txt`: every operation is on its one line, and each branch
changes one operation's description (`postflop_report` here, `postflop_auto_sizing` there). Take either side and re-record it:

```
GOLDEN_UPDATE=1 cargo test --profile fast-test -p theta-cli --test golden_cli
```

Done in the trial: the recorded file has both changes and no other, and `docs/operations.md` merges by itself and is what the merged
program prints. The merged workspace builds; theta-study, theta-cli, theta-api's golden, report, model, device and auto sizing
tests pass, and `report_model_device` on CubeCL. The full workspace suite was not run on the merge.

## Review

Independent review of 8c2bfe4d8 on 2026-12-24 by a session that did not write the branch: the code read, the tests run on lavapipe, new tests and
planted bugs. Three things fixed, each with a test that failed before.

1. **The CPU worker could solve on the GPU.** It was given no device, so its flops followed `auto`. Where `auto` had measured the GPU
   faster for these flops, a report on `both` solved all four on the GPU, two at a time, against a plan that counts one CPU tree. Against a
   model it is now told the CPU. Test: `the_cpu_worker_stays_on_the_cpu_where_auto_picks_the_gpu` (before: 0 flops on the CPU, 4 on the GPU).
2. **Threads.** Putting the model's locks on, and the one-walk answer to a model that fixes everything, ran on all the cores
   whatever the spot's `threads`, so beside the other worker's solve. They now run on the spot's threads. Test: `model_threads.rs` keeps the
   process-wide pool busy; before, the call never came back.
3. **Memory.** The GPU worker's share was planned too low where a CubeCL GPU uses the host's memory (lavapipe, integrated GPUs): 501 MB planned,
   805 taken. Now 2x the full tree and 320 MB (988). Peak memory of one process, one flop on the GPU, against the full tree's estimate, in MB:

   | Full tree | 88 | 121 | 203 | 282 | 377 |
   |---|---|---|---|---|---|
   | Peak | 403 | 482 | 572, 689 | 742 | 934, 1,067 |
   | Planned before | 132 | 182 | 305 | 423 | 566 |
   | Planned now | 496 | 562 | 726 | 884 | 1,074 |

   Metal and GPUs with their own memory keep 1.5x (not measured here). So does a report where `auto` chose both. Test: `report_memory.rs`.

**Answers.** The CPU, the GPU and both agree within the accuracy for either player as the model, chip EV, rake and ICM, a model that leaves
decisions free and one that fixes them all (`every_seat_and_payoff_agrees_on_every_device`; largest gap 0.018 % of the pot). The model's bet
frequency holds in the second solve. A report has no argument for the player's own nodelocks, so locks per class or per combo cannot reach it;
the kernels' tests cover them. With a bunching effect (one run each, 3 flops): exact weights are shared and give the CPU's EVs; marginal weights and
dead-card rivers are refused by the GPU and solved on the CPU, with the reason. The memory plan does not count exact bunching's weights, with or without a model.

**The 0.125 % gap** (AhJc5d) is the solver's own error, not the GPU's. OOP's EV in % of the pot, same spot, tighter targets:

| Target | CPU | GPU | Gap |
|---|---|---|---|
| 0.3 % | 48.999 | 48.873 | 0.125 |
| 0.1 % | 49.279 | 49.288 | 0.009 |
| 0.03 % | 49.436 | 49.424 | 0.011 |
| 0.005 % | 49.454 | not run | |

At 0.3 % both are 0.45 to 0.58 from the tight answer, so the gap is inside the convergence error, the test of principle 8 for iterative solvers. Its
cap of 1e-4 relative is for a code change on one device; this branch changes no kernel. Without the model OOP's EV is 45.05: the row is the answer to the
model, not the equilibrium.

**Cancel.** At every stage, on cpu, gpu and both, the rows that come back are the finished report's bit for bit
(`a_cancel_at_any_stage_leaves_only_whole_rows`).

**Planted bugs.** Caught: the GPU ignoring locks, the model on the wrong seat, a refused flop lost, the row's EVs left at the equilibrium (by the
API golden). Missed at first, and caught since the tests were tightened: rows in reverse order, the locks left out of the memory plan.

**Confirmed, not changed** (older than this branch):

- Plain reports on `both` have fault 1 too. The same line fixes them, but `theta tune` measures `both` that way, so it can change
  what `auto` picks: it needs a new measurement and the owner's go.
- `auto` and a model's locks: run with a tuning table that prefers the GPU, all four solves against the model ran on the GPU. A player sees
  the right answer, at a speed nobody measured; the time is also recorded as an unlocked solve's (by reading), which can tilt later choices of
  `auto`. Smallest fix: `device::start` and the recording in `run_solver_loop` ask whether the game has any lock, not whether the user's list is empty.
- 16-bit storage and a model: the report ends with "turn compression off before locking", after the first flop's whole solve (32 s in the test),
  on every device; no row is returned. Compact storage takes a model. Smallest fix: with a `villain_model`, the automatic storage goes from f32 to compact,
  and an explicit `16bit` is refused before anything is solved.
  **Fixed 2026-12-24** on `theta-report-model-16bit`, below.
- With two flops, the CPU worker may take both before the GPU worker starts.

**What ran.** On the branch: the CPU suites of theta-runtime, theta-postflop, theta-study, theta-api and theta-cli (809 pass, counting the signal test, which fails
under `nohup` and passes in the foreground); on lavapipe `report_model_device` (9), `report_memory`, `model_threads`, `device`, `gpu`, theta-study and
theta-postflop's estimate, nodelock, fault and kernel tests, all pass. No new clippy warning (CPU, CubeCL, macOS with `gpu` and with both GPU features); Windows
type-checks. check-arch, check-docs, secret-scan and path-scan pass.

**Trial merge** with the eleven READY branches of HANDOFF.md, `theta-gpu-build-tests` and `theta-fgs-auto-depth`: the only conflict is `ops_json.txt` (with
`theta-autosize-complete`, again with `theta-fgs-auto-depth`), recorded again as above; both descriptions are in it. The workspace builds; theta-study,
theta-cli, theta-api's goldens and device tests, and the lavapipe report tests pass. The full workspace suite was not run on the merge.

**Not checked**: Metal, NVIDIA, AMD, an integrated GPU's memory, any timing.

### The reviewer's changes, read by the branch's author (2026-12-24)

The session that wrote the branch read 8c2bfe4d8 to ee888f27e, code and tests. The three fixes are right. With each one undone its test fails, for the reason
given above: the CPU worker follows `auto` (0 flops on the CPU), the plan is 1.5x (501 MB planned, 805 taken), the locks go on the process-wide pool (the call
waits for it).

Two small faults found in the new code, fixed in 30a21178, **which nobody else has read**:

- `with_game_on` starts the spot's threads, and a model put on without a solve (`postflop_play_as_model` with `max_iterations` 0), or an error, left them
  running until the next solve. They are now let go. Test: `a_model_leaves_no_threads_on_the_spot` (fails without the fix).
- CubeCL's own Metal runtime (a Mac with `THETA_GPU_KERNEL=cubecl`, for comparison only) copies the rows within the Mac's one memory but was planned as a GPU
  with its own. It now counts as the host's. By reading only: there is no Mac here, and no test covers it.

Run on 30a21178: `report_model_device` (9), `report_memory` (988 MB planned, 805 taken), `model_threads`, `device`, `models_ops` and `audit_postflop` on lavapipe;
theta-study (93); theta-postflop's kernel, CubeCL and estimate tests; `golden_api`; pre-ci with clippy: all pass. Largest gap of `every_seat_and_payoff_agrees_on_every_device`: 0.018 % of
the pot, as above. Not run again: the full suites, the trial merge, a build for macOS. Taken from the review without repeating it: the bunching, 16-bit and tighter-target figures.

## Follow-up: 16-bit storage and a model (branch `theta-report-model-16bit`, 2026-12-24)

A report against a model whose flops did not fit in f32 was solved in 16 bits and then failed as a whole. Now (CPU and GPU builds alike):

- The automatic storage of these reports goes from f32 to compact. `estimate_only` and the plan of `device: "both"` say so too.
- An explicit `storage: "16bit"` is refused before anything is solved. So is `trust` below 1 with compact or `low_memory`, or where f32 does not fit: a
  partly trusted read needs the average strategies, and it failed after both solves.
- Plain reports are unchanged: 16-bit where it fits.

**What compact changes in the answer.** The model's locks hold on every street, the river's 8-bit rows too (it bets 60 % of the time, as told), and OOP's answer
reaches its accuracy. But the model is fitted to the solved strategy, and compact keeps the last strategy, not the average. On Kh7d2c5s (pot 100, 200
behind, no ante) the equilibrium's OOP EV was 48.96 in f32 and 48.98 in compact, while the model, which has no bet size of its own, went all-in 8 % of the time on
the turn in f32 and never in compact. OOP's EV against it: 68.76 (f32, 0.013 % exploitable) and 68.86 (compact, 0.033 %). On the flop Kh7d2c, with bets on every street,
it was 75.08 and 73.72: 1.4 % of the pot apart, more than the solves' own error (0.76 % bound). Both answer the model they were given; they are not the same model. One flop is not the size of the
effect: over the 22 cases of the review below it is usually up to about 5 % of the pot, once 19.3 %, and at most 1.7 % with a `bet_size_pct`.

**Memory.** The limit is checked without the model's locks, as before: up to 4 bytes for each of that player's entries, so a compact report can take about what 16 bits
would have (by reading, not measured).

Tests: `crates/theta-api/tests/report_model_storage.rs`, CPU only. Owed: an independent review; nothing ran on a GPU.

### Independent review of the follow-up (2026-12-24, on 050eab10)

By the session that wrote the shared reports, not this follow-up. The fix is right for reports: with it undone, `report_model_storage` fails (automatic
storage 16-bit; "turn compression off before locking" after the solve). Confirmed and fixed here:

1. **Memory.** A compact report against a model could take twice its limit: 693 MB peak under a limit of 360 (plan 294; 264 without the model). The plan
   left out the locks (up to 4.5 bytes for each of that player's entries, a river row being 1) and counted on sharing the river's subtrees, which the locks
   build for good. Now both are counted. On the same spot (pot 1000, 4000 behind, no ante, bets 33 % and 75 %): 916 MB planned, 636 taken with a model that leaves decisions
   free, 984 with "station", which fixes all of them, so still up to 7 % over. A limit the locks do not fit is refused before solving.
2. **`compact_avg` with trust below 1** passed the new check and failed after both solves. Refused before.
3. **Same kind of failure, older**: Pio's algorithms, an unknown `player` or `aggressor` failed after the first flop's solve. Refused before.

**How far compact is from f32.** OOP's EV against the model (IP bets 60 % of the time, no number facing a bet), compact less f32, in % of the pot. Pot 100, no
ante, one 75 % bet a street and all-in raises, cap 2, accuracy 0.3 %. In brackets the four solves' exploitabilities added up. "Last" is f32 without sums
(`low_memory`), "tight" f32 at 0.1 %.

| Stack | Model | Flop | f32 EV | tight | last | compact |
|---|---|---|---|---|---|---|
| 200 | no size | Kh7d2c (rainbow) | 91.44 | -0.43 | -5.03 | -4.93 (0.92) |
| 200 | no size | 9s8s4d (two-tone) | 86.43 | +0.27 | -3.23 | -3.27 (1.01) |
| 200 | no size | Ah9h5h (monotone) | 89.01 | +0.04 | -0.24 | -0.26 (0.79) |
| 200 | no size | QsQd6h (paired) | 136.89 | +0.27 | +0.88 | +1.31 (0.76) |
| 200 | no size | Tc7d3s (rainbow) | 58.91 | +0.24 | +0.17 | +0.18 (0.84) |
| 200 | no size | JhTh8c (two-tone) | 66.21 | +0.02 | -0.49 | -0.51 (0.75) |
| 200 | 75 % size | Kh7d2c (rainbow) | 85.07 | +0.15 | +0.78 | +0.80 (0.97) |
| 200 | 75 % size | 9s8s4d (two-tone) | 82.15 | +0.21 | +0.13 | +0.15 (1.04) |
| 200 | 75 % size | Ah9h5h (monotone) | 86.80 | +0.16 | +1.74 | +1.72 (0.81) |
| 200 | 75 % size | QsQd6h (paired) | 132.96 | +0.32 | +0.63 | +0.75 (0.94) |
| 200 | 75 % size | Tc7d3s (rainbow) | 57.84 | +0.15 | +0.85 | +0.86 (0.90) |
| 200 | 75 % size | JhTh8c (two-tone) | 64.48 | +0.21 | +0.19 | +0.24 (0.84) |
| 100 | no size | Kh7d2c (rainbow) | 75.97 | +0.26 | -0.42 | +0.22 (0.91) |
| 100 | no size | 9s8s4d (two-tone) | 68.17 | +0.26 | +0.19 | +0.20 (0.94) |
| 100 | no size | Ah9h5h (monotone) | 72.26 | +0.15 | +0.95 | +1.02 (0.87) |
| 100 | no size | QsQd6h (paired) | 106.36 | +0.10 | -0.96 | -0.92 (0.81) |
| 100 | no size | Tc7d3s (rainbow) | 55.30 | +0.66 | +1.23 | +1.02 (0.88) |
| 100 | no size | JhTh8c (two-tone) | 58.09 | +0.08 | +0.09 | +0.02 (0.92) |
| 400 | no size | Kh7d2c (rainbow) | 105.90 | +0.56 | -3.61 | -4.91 (1.13) |
| 400 | no size | 9s8s4d (two-tone) | 109.28 | -0.08 | -3.02 | -3.41 (1.15) |
| 400 | no size | Ah9h5h (monotone) | 116.61 | +0.19 | -3.57 | -2.69 (1.27) |
| 400 | no size | QsQd6h (paired) | 189.81 | -0.06 | +0.42 | +19.28 (0.98) |

- Of 16 cases without a bet size, 6 are inside the solves' own error and 4 just outside it (0.9 to 1.3 %); 5 are 2.7 to 4.9 % and one is 19.3 %. With a bet size of 75 %
  (6 cases, 200 behind) one is outside it, by 1.7 %. f32 against itself at a tighter target moves at most 0.7 %.
- "Last" follows compact on every line but the 19.3 % one (below): the cause is the last strategy in place of the average, not the 8-bit rows. `compact_avg`, which keeps an average, gave 90.95 on the first
  line's spot (f32 91.44, compact 86.51).
- **The 19.3 %** (QsQd6h, 400 behind): at equilibrium IP bets after a check 3.7 % of the time in f32 and 0.2 % in compact. To reach 60 % the fit scales up what
  is there, noise included: 54 % bets of 75 % and 6 % all-in in f32, 13 % and 48 % in compact. With a bet size of 75 % the two EVs are 172.39 and 173.85. This weakness is the fit's
  own and is there in f32 too: where the player almost never bets, a model without a size gets sizes from solver noise.
- **The answer does not say so** (it does now: "Second reading" below). Neither the row nor `run_device` names the storage a flop was solved in; only `estimate_only` does. In one report some flops can fit in f32 and
  others not. Nothing here was changed: the owner's call.

Not changed: a report that does fit in f32 is planned without its locks (limit 2,014 MB: peak 2,048 and 2,392). `postflop_play_as_model` and `postflop_lock` on a spot solved in 16
bits still say "turn compression off before locking", without naming a way out. On a GPU a compact report's solve against a model that leaves decisions free runs on the CPU, with the reason.

Not checked: wide ranges in the table above (25 hands a player there), river-only or ICM spots, Metal, a full suite.

Run after the fixes: `report_model_storage` (4), `models_ops`, `audit_postflop`, `storage_auto`, `reports`, `golden_api` and `device` on the CPU, theta-study (93), theta-postflop's estimate tests,
`report_model_device` and `report_memory` on lavapipe, pre-ci with clippy, check-docs: all pass.

### Second reading, and the storage named in the answer (2026-12-24)

By the session that wrote the follow-up, not the patch above. Read against the code: the locks' bytes and the river subtrees they build for good are counted in every compact estimate, and only there; the
refusals come before any solve. Nothing in the patch had to change.

Added, as the coordination asked: each row has `storage`, the report `flops_by_storage`, and a report whose model was fitted to the last strategy says so (`storage_note`, also in the text;
`villain_model.fitted_to` in the row). It covers `low_memory` in f32 as well as compact: the "last" column above shows it moves the EVs the same way. The fit itself is unchanged.

Goldens: `postflop_report`, `_queue` and `_settle_off` gain `storage` in each row and `flops_by_storage`, nothing else (key order kept).

Run: theta-study, theta-api and theta-cli on the CPU, 495 pass; check-arch, check-docs, no new clippy warning. Nothing on a GPU.
