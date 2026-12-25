# No WGSL on a Mac (2026-12-24)

Decided 2026-12-24: on macOS Theta offers and uses two GPU routes, its **native Metal kernels** (the default) and
**CubeCL on its own Metal runtime** (`THETA_GPU_KERNEL=cubecl`). CubeCL's WGSL route (wgpu) is not offered, picked, raced,
tuned or tested there. Linux and Windows keep wgpu / Vulkan / DX12 exactly as before.

Why: on an M3 Pro the route missed three of the CPU's bars on the turn Ks7d2c5h (pot 100, 150 behind, no ante) where CubeCL's Metal runtime passes them:

| test on main 5b176dfe8 (M3 Pro) | WGSL route | CubeCL's Metal runtime | bar |
|---|---|---|---|
| mean strategy gap to the CPU, turn (two tests: `wgsl`, `auto`) | 0.00604 | 0.00009 | 0.006 |
| last iterate with exact bunching, 10 iterations: exploitability (CPU 9.260) | 9.068 | 9.259 | 0.01 |

## What changed

- **wgpu is not in a Mac build.** CubeCL's Metal runtime is a crate of its own (`cubecl-metal`) that does not use wgpu, so nothing
  of it is lost. A cargo feature cannot depend on the system but a dependency can: theta-postflop's `Cargo.toml` names
  CubeCL twice, with `wgpu` off macOS and `metal-native` on macOS. The code of the route is compiled off macOS only.
- **Features.** `gpu-cubecl` on a Mac now builds CubeCL's Metal runtime (before: wgpu, unless `gpu-cubecl-metal` was given too).
  `gpu-cubecl-metal` still works and means the same. `gpu-cubecl-msl` (wgpu's MSL on Metal) is gone; `gpu-cubecl-spirv` on a Mac does not build: with a
  Vulkan SDK installed Theta's own error says why; without one CubeCL's build script stops first and asks for the SDK, which would not help.
- **Asking for it is refused, never swapped.** `THETA_CUBECL_RUNTIME=wgpu` and `THETA_GPU_KERNEL=wgpu` (or `wgsl`) on a Mac give a reason that
  names both routes, on every path and whichever kernel would have run: the shared device decision
  (`theta_runtime::device::decide`: solves, reports, preflop) and the postflop kernels' own choice (`gpu_kernel::family`,
  `gpu_cubecl::device`; 2-way and 3-way). `gpu_only` is an error, `gpu` and `auto` solve on the CPU and say why. Before, a
  Mac on native Metal ignored `THETA_CUBECL_RUNTIME`. No CLI, API or MCP argument and no control in the app names a route: they take `device` only.
- **Tuning.** `theta tune` races what the build has, so the route cannot be a candidate. A Mac's older file may hold its times: the
  fingerprint's `features` now say `gpu-cubecl-metal` on a Mac, so a file from any Mac build with CubeCL is measured
  again (one with the Metal runtime too: the old file does not say which it was). Files from Macs without CubeCL stay valid.
- **Preflop on main** has no CubeCL kernel (Nash: native Metal; Monte Carlo and FGS: CPU), so only the refusal applies.

## Tests

The 11 WGSL tests are compiled on Linux and Windows only; the reason is at the top of `gpu_cubecl/tests/mod.rs`. No bar changed.
Each has a twin on CubeCL's Metal runtime that calls the same generic suite, so the cases and bars are the same. All of the twins passed
on the M3 Pro on main 5b176dfe8, before this change.

| WGSL tests | CubeCL's Metal runtime (`gpu_cubecl_metal_...`) | native Metal |
|---|---|---|
| `matches_the_cpu_kernel`, `auto_matches_the_cpu_kernel` (rivers, turn Ks7d2c5h, last iterate) | `matches_the_cpu_kernel` | `gpu_matches_the_cpu_kernel`, `subtree_matches_the_cpu_kernel`, `*_low_memory_matches_the_cpu_kernel` |
| `bunching_matches_the_cpu_kernel` (river, turn Ks7d2c5h; with sums and last iterate) | `bunching_matches_the_cpu_kernel` | `gpu_matches_the_cpu_kernel_with_exact_bunching` (with sums); **new:** `gpu_low_memory_matches_the_cpu_kernel_with_exact_bunching` (last iterate) |
| `compact_matches_the_cpu_kernel` | `compact_matches_the_cpu_kernel` | `gpu_compact_...`, `subtree_compact_matches_the_cpu_kernel` |
| `16bit_matches_a_cpu_16bit_solve` | `16bit_matches_a_cpu_16bit_solve` | `subtree_16bit_matches_a_cpu_16bit_solve` |
| `encoder_...`, `16bit_rounding_matches_the_cpu` | the same two | `gpu_encoder_matches_the_cpu_bit_for_bit`, `metal_16bit_rounding_is_the_cpus_bits` |
| `cache_keeps_the_bits` | `cache_keeps_the_bits` (and equal to native Metal's bits) | compared there |
| `readbacks_agree`, `chunked_copies_keep_every_bit` | the same two | `chunks_give_the_same_bits_as_one_run` |
| `unchecked_is_the_checked_bits` | `unchecked_is_the_checked_bits` | `checked_reduced_runs_give_the_same_bits` |

3-way (`gpu3_cubecl_*`) ran on CubeCL's Metal runtime on a Mac already. The new native test closes the one gap: the case WGSL
missed (turn, bunching, last iterate) had no native Metal test. It missed its first bar on Metal and was changed: see "After the Mac's run".

New: `a_mac_refuses_the_wgsl_route_by_name` and `a_tuning_file_of_the_wgsl_route_is_not_trusted` (every system),
`theta-api/tests/mac_no_wgsl.rs` (macOS: 2-way, 3-way and preflop with `gpu_only`, `gpu`, `cpu`).

## Public CI

- **macOS jobs never had GPU coverage**, so none is lost: `test macos-arm64` / `macos-x86_64` build the workspace with default
  features (no GPU kernel), and `gpu tune macos-x86_64` (nightly, on demand) builds `gpu` only and checks that tuning picks the CPU. The nightly unsafe
  checks on macOS run native Metal's modules (`gpu`), not CubeCL. They cover the same after this change.
- `gpu cubecl linux-lavapipe` and `windows-warp` run every WGSL test as before.
- **New in the `lint` job (Linux): `scripts/check-mac-gpu.sh --type-check`.** It asks cargo what a Mac GPU build links (no
  wgpu; Linux and Windows still have it) and type-checks that build with its tests. With `cubecl/wgpu` put back into the feature it fails on both Mac targets (tried).
- Metal results themselves still come only from a real Mac.

## After the Mac's run

On the M3 Pro 118 of 119 GPU tests passed at 996335c26. The miss was the new native test: last iterate, exact bunching, turn Ks7d2c5h, 10 iterations: exploitability
9.209 against the CPU's 9.260 % of the pot (bar 0.01). The Mac session traced it to **exact ties, not wrong values**: after iteration 2, 144 of 77,600 rows play otherwise, all at one
river decision whose two regrets are exactly 0 on the CPU (50/50) and about 8e-6 apart on native Metal (100/0). Every other row agrees, and putting only
those rows into the CPU's solve gives Metal's gap. CUDA misses the same comparison for the same reason
(`theta-cuda-bunching-low-memory`, reviewed at 45dd4f7bb, whose form this test now has):

- **One iteration from the CPU's own state**, after 0, 1, 2, 4, 9 and 39 iterations: every regret within 1e-5 of the largest (`gpu_step_check`, for every kernel). The second player's rows are
  compared where the first player's strategies agree, and more than half of the states must allow that. This is the strict part.
- **One solver's five iterations are five solvers of one iteration each**, bit for bit.
- **Whole solves**: the river at 80 iterations as before; the turn at 320, where it has converged: both under 0.12 % of the pot, and the bars every other
  bunching solve has (exploitability and EVs 0.2 + a tenth of the exploitability, hand EVs 0.5 + it). Those are wider than the removed 0.01 and 0.05 at iteration 10.

The check has its own tests on every machine: the CPU agrees with itself, and regrets 0.01 % off fail. **The changed native test has not run on Metal yet.** The command, for the Mac:

    THETA_GPU_TEST=1 cargo test --profile fast-test --locked -p theta-postflop --features gpu,gpu-cubecl --lib -- gpu_low_memory_matches_the_cpu_kernel_with_exact_bunching gpu_step_check --nocapture --test-threads 1

It should run 3 tests. If it stops at "the second player compared at N of 6 states only", ties hid too much of the second player: send the `step` lines, do not lower the count.

## Checked here (Linux, no Mac)

| check | result |
|---|---|
| What a Mac GPU build links (`check-mac-gpu.sh`) | no wgpu on arm64 and Intel; Linux and Windows still have it |
| Type-check, macOS arm64, features `gpu,gpu-cubecl`, tests and examples | passes |
| Type-check, Windows (msvc), feature `gpu-cubecl`, tests and examples | passes |
| CubeCL suite on software Vulkan (lavapipe, CI's `medium` spots) | 14 passed, 0 failed: all 11 WGSL tests ran |
| Router, locks, every-kernel checks, plan bounds, failed steps, same device | 19 passed, 0 failed, 1 ignored |
| 3-way on the same device | 10 passed, 0 failed, but the solves were **skipped**: this driver fails the double-float probe, so the 3-way solver refuses it |
| CPU workspace suite (nextest, all but theta-check) | 1,751 passed, 0 failed, 33 skipped |
| New API tests with `gpu-cubecl` on software Vulkan | pass (on Linux the request for wgpu is not refused) |
| clippy, macOS and Linux GPU builds | nothing on an added line |
| check-docs, check-arch `--strict`, path scan, secret scan | pass |

Nothing here ran on Metal.

## For the Mac

From `theta/`. Expected: no `wgsl` or `auto_matches` test in the list, 0 failed, none skipped.

```
scripts/check-mac-gpu.sh
THETA_GPU_TEST=1 cargo test --profile fast-test --locked -p theta-postflop --features gpu,gpu-cubecl --lib -- gpu --nocapture --test-threads 1
THETA_GPU_TEST=1 cargo test --profile fast-test --locked -p theta-postflop --features gpu,gpu-cubecl --lib -- exact_bunching metal_bunching metal_matches --nocapture --test-threads 1
cargo test --profile fast-test --locked -p theta-api --features gpu,gpu-cubecl --test mac_no_wgsl -- --nocapture
cargo test --profile fast-test --locked -p theta-api --features gpu --test mac_no_wgsl -- --nocapture
cargo test --profile fast-test --locked -p theta-runtime --lib -- device
cargo test --profile fast-test --locked -p theta-api --features gpu,gpu-cubecl --lib -- tuning_file_of_the_wgsl
```

The third command is the short one, worth running first: it holds the new native test and the cases WGSL missed. If the new test misses its bar,
that is a finding about native Metal, not a reason to loosen it. By hand, with both kernels built:

```
cargo build --profile fast-test --locked -p theta-cli --features gpu,gpu-cubecl
A='{"board":"Ks7d2c5h","pot":100,"stack":150,"oop_range":"AA,KK,AK,KQ,QJ,JT","ip_range":"AA,KK,AK,KQ,QJ,JT","max_iterations":50,"cache":false,"device":"gpu_only"}'
target/fast-test/theta --json call postflop_solve "$A" | jq .run                                  # native Metal
THETA_GPU_KERNEL=cubecl target/fast-test/theta --json call postflop_solve "$A" | jq .run          # "CubeCL metal: ..."
THETA_CUBECL_RUNTIME=wgpu target/fast-test/theta --json call postflop_solve "$A"                  # refused, names both routes
```

## Merging with branches in work

- **Resolved and tried by the review: `merge/resolve.mjs`** (see "Review"). `theta-preflop-mc-gpu-fixes` and `theta-fgs-gpu` move the device choice to `theta-runtime/src/cubecl_device.rs` and turn on
  `cubecl/wgpu` in three crates' features (theta-runtime, theta-postflop, theta-preflop). Whichever merges second gives all three the two target tables of
  theta-postflop's `Cargo.toml` and carries the `cfg(target_os = "macos")` lines of `gpu_cubecl.rs` over. Their preflop paths go through `decide`, so the refusal holds
  there too. `scripts/check-mac-gpu.sh` fails until this is done.
- `theta-bunching-default`, `theta-gpu-speed-1224` and `theta-cuda-bunching-low-memory` each add a test on `cubecl::wgpu`: it needs
  `#[cfg(not(target_os = "macos"))]`. `--type-check` fails until it has it.
- Commands in older notes with `gpu,gpu-cubecl,gpu-cubecl-metal` keep working.

`docs/guide/theta_solver.tex` and older results describe the measurements of their day and are unchanged.

## Review (2026-12-24)

By a session that did not write the work, at 996335c2. No Mac and no rented machine.

**Does a path still reach or name wgpu on a Mac? No.** Every place that picks a kernel was followed: 2-way and 3-way solves, reports, realization's
flops, the leaf-net labels and preflop Nash go through `theta_runtime::device::decide` or `gpu_kernel::family`; `theta tune` uses `gpu_ready`,
which asks `family`. The app has no list of devices: its badge shows the answer's own `run`, and nothing in it names wgpu. FGS and the Monte Carlo engine have no GPU path on main. No setup or packaging script and no CI job builds a
Mac with CubeCL. What still names it is history (the README's findings, comments) and the adapter messages of Linux and Windows.

**Linux and Windows: the same build.** Packages, versions and features resolved by cargo, before and after, are equal for x86_64 and arm64 Linux and for Windows, with no GPU
feature, `gpu-cubecl`, `gpu-cubecl-cuda` and `gpu-cubecl-spirv`, build and dev dependencies included (24 comparisons). `Cargo.lock` loses two macOS-only entries
of `cubecl-wgpu` (its MSL compiler's). The runtimes and their order are the same; one message differs (the retired kernel's no longer offers Metal through wgpu).

**The twins.** Each `gpu_cubecl_metal_*` test calls the generic suite of its WGSL test, so it cannot have other bars. The new native test has
the suite's boards, ranges, iterations and bars; it runs the breadth-first Metal kernel, the one a user gets there (the subtree kernel refuses bunching).

**The 3-way solves skipped on software Vulkan** are covered on Linux by the kernel being the same: its state after 21, 6 and 4 iterations on river, river_big and
turn_mid hashes to the same bits before (5b176dfe8) and after, in compensated f32 (`THETA_GPU3_DF=0`, which needs no probe) on lavapipe. In double-float the last evidence is the CUDA
runs of the same kernel (`theta-gpu-twins-1223`, `3way_icm_gpu_2026-12-24`). On a Mac only the Mac's own run covers them.

**Fixed:** `check-mac-gpu.sh` reported "wgpu runtime is missing" when cargo itself failed for Linux or Windows (a download, say): the failure was lost
inside `case`. It now stops with cargo's error (tried with a cargo that fails). Two statements above on `gpu-cubecl-spirv` were wrong without a Vulkan SDK.
The check fails as it should on `cubecl/wgpu` put into theta-preflop's feature, and on a version that cannot be resolved it stops with cargo's words.

**Merging, tried:**

| with | conflicts | resolution |
|---|---|---|
| `theta-preflop-mc-gpu-fixes` 02ab38040, `theta-fgs-gpu` 47e53401 | `Cargo.toml` of theta-api and theta-postflop, `gpu_cubecl.rs`; then `cubecl_device.rs` if this branch and the first are merged before the second | `node results/mac_no_wgsl_2026-12-24/merge/resolve.mjs` in `theta/` after each conflicted merge |
| `theta-3way-icm-gpu` 82733e9d | `gpu_multiway_cubecl.rs`, one comment | keep `df_off` from that branch and this branch's comment on `test_clients` |
| `theta-gpu-build-goldens` 10bdd334 | none | |

What the script does, by file:

- `theta-runtime`, `theta-preflop` `Cargo.toml`: `cubecl` leaves `[dependencies]` for the two target tables (`["std", "wgpu"]` off macOS, `["std", "metal-native"]` on it);
  `cubecl/wgpu` and `cubecl/metal-native` leave the features; `cubecl-metal` and `gpu-cubecl-metal` become names for `cubecl` and `gpu-cubecl`.
- `theta-postflop` `Cargo.toml`: this branch's side, plus `theta-runtime/cubecl` and `theta-runtime/cubecl-cuda`. `theta-api`: this branch's comment, their feature lines.
- `gpu_cubecl.rs`: their re-export, with `wgpu_client_minimal` off macOS only.
- `cubecl_device.rs`: every wgpu item, FGS's f64 probe and its test among them, is `cfg(not(target_os = "macos"))`; `runtimes` is `metal` alone on a Mac; `wgpu_refusal` answers for the name.

Merged in both orders the result is the same tree. It links no wgpu for either Mac target, type-checks for macOS arm64
with its tests, and on software Vulkan its device, Monte Carlo and FGS kernel tests pass (theta-preflop 42, theta-runtime 12, none failed).
The merge with `theta-3way-icm-gpu` type-checks for macOS too.

**Run on this branch** (Linux, lavapipe, CI's `medium` spots): the CubeCL suite, router, locks, plan and failed steps 24 passed; 3-way and device tests passed, its
solves skipped as above; the device tests of theta-api, the new one among them, pass but for `a_gpu_left_unused_is_loud`, which fails the same way on
main with only a software adapter (fixed on `theta-gpu-build-tests`). Type-checked with tests: macOS arm64 with `gpu`, with `gpu-cubecl` and with both; Windows with
`gpu-cubecl`. The CPU workspace suite was not run again.

**Not checked:** anything on Metal; whether FGS's kernel is accepted by CubeCL's Metal runtime (it asks for f64, which Apple GPUs lack, so a refusal with the reason is expected).
