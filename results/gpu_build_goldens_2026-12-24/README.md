# API goldens in GPU builds (2026-12-24)

Branch `theta-gpu-build-goldens`, on `theta-gpu-build-tests` (740b0848). One test file changes, `crates/theta-api/tests/golden_api.rs`;
no engine code, no golden recorded again.

**The fault.** In a build with the Metal kernels, ten cases of `golden_api` failed on an M3 Pro (`gui_nash_session`, `models_preflop`, `nash_*`,
`study_modes`; `results/mac_checks_2026-12-23` on `theta-mac-checks-1224`). Numbers matched. A preflop solve with the bunching effect stays on the CPU,
since the preflop GPU kernel does not do bunching, and only a build with that kernel says so: the answer gains a block
`"run": {"device": "cpu", "device_note": "auto chose the CPU: bunching: ..."}`. The goldens, recorded without the kernel, have none.

**The rule now.** Where no `run` was recorded, one is accepted only in a build with the preflop kernel (feature `gpu`, macOS) and only if the whole
block is the CPU and exactly that note (`nash_gpu::BUNCHING_REFUSAL`), or the note that there is no Metal device. With the rule of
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
