# The eighth merge (saves) with the main that has no DirectX 12 (2026-12-25)

`theta-merge-20261225-8` (`a9d358c70`, `3f9785442`, last `68ec7b109`), main (`959ecbd8c`) and the nodelocks on the GPU (`theta-nodelock-gpu`, `e1a9eb1fc`). What the eighth merge does is in `merge_2026-12-25-8/README.md`; this is only what meets.

## Text conflicts

| File | Settled |
|---|---|
| `.github/workflows/gpu.yml` | the step "Saves and memory counts with a GPU" goes into the job as main split it, on Linux and in the Windows job `program`, through `scripts/ci-gpu-tests.sh` |
| `theta-cli/tests/golden/ops_json.txt` (at `3f9785442` and at the nodelocks) | recorded again, not merged by hand; `docs/operations.md` generated again |
| `.github/workflows/gpu.yml` (the nodelocks), 3 places | the API programs of the GPU jobs: each side had added one to the same list, both stay (`gpu_multiway_locks`, `saved_without_vulkan`) |

`68ec7b109` had no text conflict.

## What meets without a conflict

| Pair | What could be wrong without an error | What notices, or why it is right |
|---|---|---|
| the matrix of saves and a job whose GPU is gone | **it would have passed on the CPU alone**: the matrix asked `gpu_ready()` and went on without, half its cells, under `THETA_GPU_TEST=1` too; the memory count beside it skipped | `device::gpu_for_tests`: with `THETA_GPU_TEST=1` a missing GPU fails, and another device than `THETA_GPU_TEST_DEVICE` too. The check moved from theta-postflop's tests to `cubecl_device`, for every crate |
| a save opened for `gpu_only` and the new refusals (no usable Vulkan, a card passed over, `WGPU_BACKEND=dx12`) | the file does not open, or a solve goes on elsewhere without a word | `theta-api/tests/saved_without_vulkan.rs`, new: opens and reads for every device; `gpu_only` refuses to solve on, with the machine's own reason; `gpu` and `auto` go on on the CPU |
| the list of refusals (`REFUSED`) and WARP's | an entry nothing meets, or WARP's refusals (16 bits, bunching, locks written out in full) counted as rules | none named WARP; a stale entry fails the matrix |
| the count of the tree a GPU solve builds, and locks | WARP wrote a locked tree out in full, which the new count did not know | that case went with WARP: the kernels expand for exact bunching, 16 bits and the split only, as counted |
| notes that name the card passed over, and "nothing of the writer's machine in a file" | another person's graphics card in a shared file | a spot's file: read, it takes ranges, settings, results and locks, never `run` or a device's note. **A report's file does carry one** (open, below) |
| tuning files | an opened spot's `auto` on a file measured on DirectX 12 | such a file is stale by its fingerprint; the opener reads no device from the save |

## Nodelocks and saves

Nodelocked solves of the GPU come through a file, 2-way, 3-way and before the flop; no row of the round trip had one. Two faults showed, neither of them the GPU's:

| Fault | Now | Row |
|---|---|---|
| **A nodelock no solve had followed yet** (`max_iterations` 0), saved or set aside for want of memory: opened again it went on with the averages of the game before the nodelock, and without the warning that the strategies are `stale`. After 10 more iterations of a small turn the EV was 0.4 % of the pot from the spot never closed | the file says `averages_restart` and `stale`, only where it is so | `nodelocked_spots_open_as_they_were_saved_on_every_device`, "not solved" |
| **A small file** (`strategy16`) **nodelocked and solved on**: `68ec7b109` knows strategies without regrets by the file's iteration, and a nodelock sets the clock back, so the solve could come to that number again and be saved as `strategies_only` | the mark goes when the averages start again | `strategies_solved_on_after_a_nodelock_are_no_longer_strategies_only` |

Both rows failed before the change. The new rows (docs/reference/saves.md lists them): 480 cells of two players with a GPU; 3-way and 4-way with a nodelock lifted before, at and after the save; the 3-way kernel in compensated f32 on software Vulkan, saved, opened and solved on
to the same bits; a preflop hand as `.theta` and `.hrcz` (the kernel's safe twin). `postflop_load_multiway` and `load` go on on the CPU, so a 3-way or preflop file is solved on by a GPU in no operation.

The two branches together made `theta-api/src/postflop/multiway.rs` 1,004 lines, over the 1,000 `check-arch.sh` allows: why `auto` keeps a nodelocked 3-way game on the CPU is asked by the router now (`gpu_multiway_route::solve`), no longer by its one caller;
the answers are the same (`gpu_multiway_locks`; its `auto` on a card that takes 3-way solves needs an NVIDIA card or a Mac).

**Incentives** (`postflop_incentives`) were in no file, so a spot with them that was saved, set aside or copied for a ladder went on without them, silently (older than these branches). They are in the file by decision now (`incentives`, an empty
list where there are none; heads-up only, as the operation), with a row in the round trip (`incentives_are_in_the_file`). A `.cfr` has no place for them: saving one says so, and so it does of a trusted read and of what `upi` commands set.

The third read of the eighth merge, fixed here: loading a report emptied its player model (`for_a_file` did not read its own output): `a_saved_report_runs_again_against_the_same_model` goes through the operations, twice over. A player model without a number is refused, one that nodelocks nothing on a spot is said.
`averages_restart`, `stale`, `held` and `ladders` are named also where there is nothing to say.

## Checked (Linux, software Vulkan: Mesa 25.2.8, 4 shared cores)

- **With a GPU** (`gpu-cubecl`, `THETA_GPU_TEST=1`, the device named): the matrix, all 600 cells on software Vulkan, with the memory counts 172 s; the rest of `theta-study --lib` (121 tests); `saved_files`, `native_saves`, `device`, `gpu`,
  `saved_without_vulkan` of theta-api; the device choice's tests of `cubecl_device`. Until now those of the DirectX 12 removal had run outside their crate only.
- **The new guard fails when it must**: `WGPU_BACKEND=dx12` (no GPU) and `THETA_GPU_TEST_DEVICE=cuda` (another device) both turn the matrix and the memory count red.
- **Operations**: of 3 operations that differ from the common base, `nash` and `postflop_solve` are main's word for word and `postflop_load` is the eighth merge's; `docs/operations.md` is what the built program prints.
- **Time of the CI step**: 172 s here on a busy machine. Windows' steps took 0.6 to 1.5 times the Linux ones in run 51771549023, so the step runs there too, in the job `program` (16 minutes before it).
- **Without a GPU feature**: all goldens (operations, files, command line), `saved_files`, `saved_without_vulkan`.
- **Type-checked**: theta-runtime, theta-postflop, theta-study and theta-api with every test and example (`gpu-cubecl`, `reference`), and the Mac's GPU build with its tests. Clippy: nothing new in the files this merge touches.
- **Not run**: the whole suite, Windows, Metal, CUDA.

**On the fixed head `3f9785442`** (one text conflict, `ops_json.txt`, recorded again): the matrix, 600 cells, and the memory counts on software Vulkan; `theta-study --lib`; of theta-api `saved_files`, `native_saves`, `saved_without_vulkan`, `ladder`, `spill`,
`repeat_files`, the seven bunching programs, `golden_api`, `golden_formats`, all with `gpu-cubecl`; `golden_cli`; clippy.

## Open: what a saved report says of the writer's machine

`report_file::clean` takes the device, threads and memory out of the request, not out of the answer beside it. `flop.run_device` still has the workers' threads and memory and, where a GPU was asked for and refused, why
("gpu refused: NVIDIA GeForce ... (driver ...) found, but ..."); a row with a player model has `device_note`, and `villain_model.solved_again.note`. Older than either branch; the reasons name the card more often since the DirectX 12 removal. Read, not tried.
Not changed here: the saves branch is working in that file.

## A spot set aside keeps what its user asked of the machine

Found on the Mac: `spill` failed on 11 cores. A spot solved with 2 threads was read back without them, its working memory counted for every core (42 MB for 37), and so it came back in 16 bits where the limit lay between.
The threads and `memory_mb` were lost before these branches too (no file ever named them). New since the eighth merge, which takes the machine out of the file: a ladder's copy lost `gpu_share`, so on `both` it split the work
as measured, not as asked. All four now come from the open spot in memory (`opening::read_back`). The test counts 11 threads on every machine; `THETA_THREADS` sets another number.
