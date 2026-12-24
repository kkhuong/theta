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
  `gpu-cubecl-metal` still works and means the same. `gpu-cubecl-msl` (wgpu's MSL on Metal) is gone; `gpu-cubecl-spirv` on a Mac is a compile error.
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
missed (turn, bunching, last iterate) had no native Metal test. It has the CubeCL suite's bars and **has not run on Metal yet**.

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

- `theta-preflop-mc-gpu-fixes` and `theta-fgs-gpu` move the device choice to `theta-runtime/src/cubecl_device.rs` and turn on
  `cubecl/wgpu` in three crates' features (theta-runtime, theta-postflop, theta-preflop). Whichever merges second gives all three the two target tables of
  theta-postflop's `Cargo.toml` and carries the `cfg(target_os = "macos")` lines of `gpu_cubecl.rs` over. Their preflop paths go through `decide`, so the refusal holds
  there too. `scripts/check-mac-gpu.sh` fails until this is done.
- `theta-bunching-default`, `theta-gpu-speed-1224` and `theta-cuda-bunching-low-memory` each add a test on `cubecl::wgpu`: it needs
  `#[cfg(not(target_os = "macos"))]`. `--type-check` fails until it has it.
- Commands in older notes with `gpu,gpu-cubecl,gpu-cubecl-metal` keep working.

`docs/guide/theta_solver.tex` and older results describe the measurements of their day and are unchanged.
