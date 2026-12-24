# API goldens in GPU builds (2026-12-24)

Branch `theta-gpu-build-goldens`, on `theta-gpu-build-tests` (740b0848). One test file changes, `crates/theta-api/tests/golden_api.rs`;
no engine code, no golden recorded again.

**The fault.** In a build with the Metal kernels, ten cases of `golden_api` failed on an M3 Pro (`gui_nash_session`, `models_preflop`, `nash_*`,
`study_modes`; `results/mac_checks_2026-12-23` on `theta-mac-checks-1224`). Numbers matched. A preflop solve with the bunching effect stays on the CPU,
since the preflop GPU kernel does not do bunching, and only a build with that kernel says so: the answer gains a block
`"run": {"device": "cpu", "device_note": "auto chose the CPU: bunching: ..."}`. The goldens, recorded without the kernel, have none.

**The rule of this first branch** (the notes accepted today are in the last section). Where no `run` was recorded, one is accepted only in a
build with the preflop kernel (feature `gpu`, macOS) and only if the whole block is the CPU and exactly that note (`nash_gpu::BUNCHING_REFUSAL`), or the note that there is no Metal device. With the rule of
`theta-gpu-build-tests` (a missing device's note against a recorded null) that is all a GPU build may say. Any other device, note, field or
number fails, and a recorded `run` is compared as before.

## Checked

`cargo test --profile fast-test -p theta-api [--features gpu-cubecl] --test golden_api`, Linux x86_64:

| build | result |
|---|---|
| CPU (default) | 8 of 8 |
| `gpu-cubecl`, software Vulkan (lavapipe) | 8 of 8 |
| `gpu-cubecl`, no adapter (`VK_DRIVER_FILES` to a missing file) | 8 of 8 |
| a Mac's GPU build, simulated | 11 cases fail before (the Mac's names, eight of them `nash_*`), 8 of 8 tests pass after |

Simulated: `nash_gpu.rs` changed for the run to say it has the kernel and a device, and the test's own condition opened; both put back.

Planted in the simulated build, on `nash_pushfold_hu`, each caught: a recorded frequency's last digit; the device "gpu"; one character more in
the note; a `gpu_share` more in the block. The rule has a unit test of its own (`only_a_preflop_run_on_the_cpu_is_let_through`, ten assertions).
Clippy for macOS with `--features gpu`: nothing in the file.

## Not checked

The Mac itself. From `theta/`:

    cargo test --profile fast-test -p theta-api --features gpu --test golden_api

Expected: 8 passed. The simulation has one case more than the Mac's ten, which were counted on an older commit (257514c8c).

## The Monte Carlo kernel (branch `theta-gpu-build-goldens-2`, the same day)

On a merge of 10bdd334 with `theta-mc-seed-merge` e0d29075, whose preflop Monte Carlo kernel is in CubeCL builds too. There four cases gained a `run`
block, no number differing: `gui_load_session` and `saved_load` (a run repeated from a saved generator), `nash_leafnet_icm` (realization with the leaf net),
`saved_subtree_from` (a saved flop calculation). The rule is as above, the whole block and word for word; the list now also holds these three
notes, in builds with that kernel (feature `gpu-cubecl`, or `gpu` on macOS). No case brings up a note on a missing device: the engine asks for the
device last.

| build (Linux x86_64, 8 tests) | before | after |
|---|---|---|
| CPU (default) | | 8 of 8 |
| `gpu-cubecl`, software Vulkan | 4 cases fail | 8 of 8 |
| `gpu-cubecl`, no adapter | | 8 of 8 |
| with a Mac's Nash kernel, simulated | | 8 of 8 |

Planted in the CubeCL build on `nash_leafnet_icm`, each caught: a recorded frequency's last digit, the device "gpu", one character more in the note,
a `gpu_share` more in the block.

**The Nash kernel's bunching note is off the list:** since that merge bunching alone is no refusal, and the simulated Mac passes without the note. If
bunching were refused again, the goldens would now show it in a Mac's GPU build.

**Public CI** ran `golden_api` in default CPU builds only, so a fault like these showed only where somebody ran the test in a GPU build. The Linux job
`gpu cubecl linux-lavapipe` of `gpu.yml` now runs it with `gpu-cubecl` as its last step: about 2 minutes of tests plus the build
(after the step before it, theta-preflop and what needs it are built again: 1 min 22 s on 4 cores; the whole step took 3 min 9 s there).

Not checked: a Mac. The command is the one above; on macOS `gpu` alone has both preflop kernels.
