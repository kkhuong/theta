# GPU twins: CubeCL on a real NVIDIA GPU, Metal pick, warnings (2026-12-23)

Branch `theta-gpu-twins-1223`. **Base**: `origin/theta-multiway-zero-reach` (181089df). `origin/main` does not contain it
(`git merge-base --is-ancestor origin/theta-multiway-zero-reach origin/main` is false), so the branch starts there.
No ante anywhere: every spot is postflop with the dead money in the pot (pot 4,400, 3,000 behind in the dead-river and
unreached spots).

## Summary

| item | result |
|---|---|
| 1. CubeCL on NVIDIA (A40, CUDA runtime) | **19 of 19 pass**: 2-player zero-reach, the 3-way zero-reach and the other 3-way tests, the dead-card river tests |
| 1. CubeCL on the same NVIDIA GPU through Vulkan (wgpu) | 2-player zero-reach passes; **the dead-river GPU=CPU test fails** (f32 frequency gap 1.78 points, bar 1.0); the 3-way tests are refused by design (see below), so they are not covered |
| 1. CubeCL on software Vulkan (lavapipe) | 2-player zero-reach passes; **same dead-river failure** (4.29 points); 3-way refused by design |
| 2. Apple never defaults to CubeCL | test added (`gpu_kernel::selection_tests::apple_never_defaults_to_cubecl`); the selection was already right, no fix needed |
| 3. Warnings | CubeCL "value never read" (11) and the unused `native` fixed; `gpu.rs` unsafe block: could not reproduce the error, hoisted anyway (details below) |
| 4. Preflop CubeCL twin | written down below, not built |
| Pod cost | 2 A40 pods, **$0.275** (estimate rate x minutes), none left running |

## 1. What ran where

### Pod (Runpod, secure cloud, NVIDIA A40, driver 595.112.13, 96 vCPU Xeon Gold 6342, rustc 1.100.1)

Script: `scripts/gpu-cloud/gpu_twins_tests.sh` (new): builds the lib tests with `--features gpu-cubecl,gpu-cubecl-cuda`
(`fast-test` profile, 127 s), then runs `gpu_unreached_tests gpu_multiway_cubecl gpu_dead_rivers_tests` once with
`THETA_CUBECL_RUNTIME=cuda` and once with `=wgpu` (Vulkan on the A40: `THETA_GPU_ADAPTER=nvidia`), `THETA_GPU_TEST=1`.
Code: the public mirror's main (459aee49) plus a 45 KB patch (this branch plus a scratch merge of
`origin/theta-dead-rivers-gpu`, never committed, minus `results/` and the crates the tests do not build). Raw output:
`gpu_twins_cloud_2026-12-23_nvidia_a40/raw/tests_cuda.txt`, `tests_wgpu.txt`, `tests_summary.txt`, `machine.txt`.
The dead-card tests are in the scratch merge only; they are not on this branch.

**CubeCL CUDA runtime: 19 passed, 0 failed.** Gaps (GPU against CPU; exploitability in chips, EV gap in chips, frequency in
points; bars: f32 = exploitability and EV within 0.2 % of the pot, 1 point; last iterate looser):

| test | CPU expl. | GPU expl. | EV gap | freq |
|---|---|---|---|---|
| 2-player nodelock unreached (400 it) | 0.06493 | 0.06685 | 0.00040 | 0.006 |
| 3-way river_zero_reach (100 it; 6 decisions below lines an opponent left) | 0.01407 | 0.01407 | 0.00000 | 0.000 |
| 3-way river_wide | 0.12273 | 0.12270 | 0.00041 | 0.081 |
| 3-way river_growing (second opponent wider) | 0.12973 | 0.13038 | 0.00006 | 0.075 |
| 3-way river_stress | 0.05217 | 0.05127 | 0.00223 | 0.279 |
| 3-way turn_small | 0.13564 | 0.13531 | 0.00016 | 0.019 |
| 3-way turn_iso | 0.19079 | 0.19040 | 0.00015 | 0.085 |
| 3-way turn_small low memory | 0.08071 | 0.07089 | 0.00089 | 0.051 |
| 3-way flop_label_small | 1.71196 | 1.71150 | 0.00012 | 0.017 |
| dead rivers, turn Ks7d2c4h, f32 60 it | 3.48819 | 3.10870 | 0.00558 | 0.226 |
| dead rivers, turn, last iterate 300 it | 10.93210 | 6.21321 | 0.23060 | 0.467 |
| dead rivers, flop Ks7d2c, f32 | 8.90657 | 8.94758 | 0.01038 | 0.010 |
| dead rivers, flop, last iterate | 3.23847 | 3.40001 | 0.03339 | 0.044 |

Also on CUDA: 3-way terminals worst 4.1e-8 of the largest value (stress), 1.6e-11 (river), 8.0e-10 (turn); suit twins 1358 pairs,
largest strategy difference 1.24e-6 (CPU 1.13e-6); low-memory step regrets within 2.2e-7; the dead-river merged and unmerged
solves identical (exploitability 1.18618 both, locked spot; 869.439037 both after 1 iteration).

**CubeCL wgpu runtime on the A40 (Vulkan): 18 passed, 1 failed.**
- 2-player unreached: pass (0.06493 vs 0.06698, EV gap 0.00075, freq 0.159).
- 3-way (15 tests): reported `ok` but **skipped**: "refused by the 3-way solver: the device's compiler breaks double-float
  sums". That is the existing `df_refusal` (gpu_df_cube.rs: wgpu on NVIDIA's Vulkan driver loses the low word), so on
  Vulkan the 3-way GPU solve is not offered and these tests check nothing. Only CUDA (and CubeCL's native Metal) runs them.
- **FAIL** `dead_river_trees_match_the_cpu_on_every_kernel`, turn Ks 7d 2c 4h, f32, 60 iterations: exploitability CPU 3.48819,
  GPU 4.05318, EV gap 0.25594, frequencies 1.779 points (bar: 1.0). The other two dead-river tests pass.

### Software Vulkan here (lavapipe: Mesa 25.2.8, LLVM 20.1.2; `--features gpu-cubecl`)

`raw/lavapipe_unreached_and_3way.txt`, `raw/lavapipe_dead_rivers_scratch_merge.txt`.
- `gpu_unreached_tests`: pass (exploitability CPU 0.06493, GPU 0.06423, EV gap 0.00079, freq 0.164).
- `gpu_multiway_cubecl` (15 tests): all skipped as above (df refusal). Not a pass.
- `gpu_dead_rivers_tests` (scratch merge): 2 pass, 1 **fails** the same way: exploitability CPU 3.48819, GPU 3.58178, EV gap
  0.13509, freq 4.292 points.
- The `gpu-cubecl-spirv` build does not run on lavapipe at all (`create_shader_module_passthrough`: PASSTHROUGH_SHADERS not
  enabled; the 3-way tests then print a compile error and skip). Plain `gpu-cubecl` (WGSL) is what lavapipe takes.

### The dead-river failure on the wgpu runtime: minimal repro, cause not fixed

Not the dead-card merge. A temporary test (scratch, not committed) solved `dead_game("Ks 7d 2c 4h", li=false, dead)` for 60
iterations on CubeCL-lavapipe with the merge off and on: **identical** GPU numbers both ways (exploitability 3.581775, freq gap
4.2917 points against the CPU's, merged or not). The same spot on CUDA: 0.226 points; on native Metal (the dead-rivers
README): inside the bar. So CubeCL's wgpu path (WGSL, no guaranteed FMA or order, the same compilers that break
double-float sums) drifts from the CPU by more than 1 point on this narrow 4-bet spot in 60 iterations, EVs still within
0.006 % of the pot (lavapipe 0.13 chips of 4,400). The unreached-lines test on the same runtime, whose spot is the same
family, stays at 0.16 points, so it is this spot's sensitivity. Not a small clearly-right fix and the bar must not be
loosened: **open question**, whether the wgpu runtime's dead-river check should be held to the CUDA numbers (it
cannot be today), or the test pinned to cuda / Metal runtimes with the reason. Also the test stops at its first failing
class, so the other boards and the last-iterate classes did not run on wgpu.

## 2. Apple never picks CubeCL over native Metal

Where the choice is made: `gpu_kernel::family()` (default `metal` when the `gpu` feature is built on macOS, else `cubecl`);
`device: "gpu"`, `auto` (`choose_device` -> `GpuRun::start`, 3-way `gpu_multiway_route`) and the `theta tune` "gpu" candidate
and fingerprint (`portable_identity`) all go through it. `auto` and the tuning file name a device (`gpu`), not a kernel; a
`{"gpu": "cubecl"}` entry in a hand-edited tuning file only changes the note, the kernel still comes from `family()`.
No code path chose CubeCL on a Mac, so nothing needed fixing. The one way onto CubeCL on a Mac is the explicit
`THETA_GPU_KERNEL=cubecl` (kept: it is the comparison run).

To make it testable without a Mac I split the decision from the build facts (`default_family_with(metal_built)`,
`family_in(asked, metal_built, cubecl_built)`, `portable_identity_of(family)`; the public functions call them with the real
build) and added `selection_tests::apple_never_defaults_to_cubecl`: with Metal built (CubeCL built or not) an empty, `auto`,
` AUTO `, `metal`, `metal-bf`, `metal-subtree` all give Metal; `cubecl` only when named; without Metal CubeCL is the default and
`metal` is an error; the Metal family has no portable (CubeCL) identity for the tune fingerprint. Passes here. **On the Mac**
(also covers the real-build assertion): `cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl --lib -- apple_never the_kernel_family`.

## 3. Warnings

- CubeCL "value assigned is never read" (11 in `gpu_cubecl.rs`: `code16`, `nd`, `ow`, `tw`, `segb`, `reg_of`, `sweep_bx`): the
  `#[cube]` macro needs the local declared before the branch that sets it, so each function carries
  `#[allow(unused_assignments)]` with that reason. Unused `native` in `gpu_cubecl/tests/solves.rs` (`cache_bits`): read
  only on a Mac with the native kernel, so `let _ = native;`. `cargo test -p theta-postflop --features gpu-cubecl`
  builds with 0 compiler warnings.
- **`gpu.rs` unsafe block, line ~2270: not reproducible here.** I cross-checked with the Mac target on Linux
  (`cargo clippy -p theta-postflop --features gpu[,gpu-cubecl,gpu-cubecl-metal,gpu-cubecl-msl] --target aarch64-apple-darwin
  --all-targets -- -W clippy::multiple_unsafe_ops_per_block -W clippy::undocumented_unsafe_blocks`; setup: `rustup target add
  aarch64-apple-darwin`, `libzstd-dev pkg-config`, `ZSTD_SYS_USE_PKG_CONFIG=1 PKG_CONFIG_ALLOW_CROSS=1`, which avoids
  building zstd's C code for macOS): no error, and no `multiple_unsafe_ops` warning anywhere in `gpu.rs`. The nearest
  candidate is the `params!` macro (the `setBytes` call whose arguments hold `NonNull::from(p).cast()` and `size_of`); it
  now builds the pointer and size before the block, so the block holds the one unsafe call, with its SAFETY note. The site
  count in `safety/unsafe_sites.toml` is unchanged (no block added or removed). If clippy still errors on the Mac, the
  exact line is needed: it may be a clippy newer than 1.97 or a state of `gpu.rs` that this branch does not have. The lint does
  fire (not an error: the files do not deny it) in `gpu_cubecl.rs` (a 15-operation launch block) and `gpu_cubecl/tests/mod.rs`,
  which `safety/` does not gate.
- Left alone: 22 style warnings in `gpu_cubecl.rs` (collapsible `if` inside `#[cube]` code, where collapsing changes what the
  macro compiles; needless borrows) and the ~100 in the rest of the crate; none in lines this branch touches.
- `rustfmt`: the touched files are not rustfmt-clean before or after (long lines; 46 hunks in `gpu_kernel.rs` before, 49 after
  counting my new signatures); I did not reformat whole files.

## 4. Preflop GPU has no CubeCL backend (Metal only): what a twin needs

Today (`crates/theta-preflop/src/nash_gpu.rs`, `nash_gpu/metal.rs`, `nash3.metal`; class `preflop.nash`): each flush of
the enumerated engine is one batch of independent tasks (three-way showdown table rows, triple weights), one thread per
(task, class x), double-float arithmetic. The host side is already backend-neutral: `Batch` packs and bounds-checks
(`Batch::check`), `reference()` is the kernel in Rust bit for bit, `trait Backend { fn run(&mut self, &Batch) -> Result<Vec<Df>> }`,
`decide`/`refusal` route. A CubeCL twin needs:

1. **A CubeCL kernel `nash3`** with the same operation order as `reference` / `nash3.metal` (two_sum, quick_two_sum, df_mul with
   fma, df_add; `PERMS[6][13]` as a comptime or constant table; `acc[13]` of df as a local array; heads, idx, hands, results,
   freq, out as `Array<f32>` pairs or `Line<f32>`), 169 x tasks threads. theta-postflop already has the pieces in
   `gpu_df_cube.rs` (`Df`, `df_add`, `df_mul`, `df_canary`, `df_refusal`); theta-preflop does not depend on theta-postflop,
   so either move `gpu_df_cube.rs` to theta-runtime (or a small shared crate) or copy it with a header and a test that the two agree.
2. **Which devices**: the kernel is only correct where double-float survives the compiler. Measured: CubeCL CUDA yes (3-way
   terminals 1e-8 to 1e-11 above), native Metal runtime (`MTLMathMode::Safe`) yes, wgpu on Metal and wgpu on NVIDIA Vulkan and
   lavapipe no (`df_refusal`). So the twin runs on CUDA (and CubeCL's native Metal for comparison); every wgpu runtime is refused
   with that reason. Ask `df_refusal` at `ready()`.
3. **A `Backend` for CubeCL** (`nash_gpu/cubecl.rs`, feature `gpu-cubecl` in theta-preflop, `gpu-cubecl-cuda` for CUDA): upload
   the 92 MB double-float three-way table once per solving thread, per batch upload heads / idx / hands (the Metal path uses
   shared memory; a discrete GPU pays PCIe both ways, so the batch size at which the GPU wins must be measured, and `auto`
   picks the GPU only where `theta tune` measured it faster), read `out` back, mark result slots unwritten first and verify
   (`gpu_fault::UNWRITTEN`), return the device's errors so the CPU solve takes over, as the postflop kernels do.
4. **Routing**: `ready()` / `refusal()` / `decide` today say "Metal: feature gpu, macOS". They need the same family choice as
   postflop (`gpu_kernel::family`: Metal on Apple, CubeCL elsewhere, never CubeCL on a Mac by default) and the tune class
   `preflop.nash` kernel identity in the fingerprint.
5. **Tests**: the same ones the Metal backend has (`nash_gpu/tests.rs`): CubeCL output equals `reference()` bit for bit
   (`THETA_GPU_TEST=1`: a missing device fails, a refusal is reported as skipped, never as a pass), `AGREEMENT` 1e-12 against
   the f64 CPU path, the whole-solve EV tolerance 1e-6 (`SOLVE_EV_TOLERANCE`), HRC mode refused, a failed step is an error.
   They cannot run on lavapipe; run them on a CUDA pod (`gpu_twins_tests.sh` with `THETA_TWINS_FILTERS=nash_gpu`).
6. **Unsafe gate**: `BufferArg::from_raw_parts` launches are `unsafe`: one op per block with its SAFETY note, sites in
   `safety/unsafe_sites.toml`, the indices already checked by `Batch::check` before launch.

## What I could not run

- Anything Metal on this Linux machine. On the Mac: the item 2 command above; `cargo clippy -p theta-postflop --features
  gpu,gpu-cubecl,gpu-cubecl-metal --all-targets` (the native lints); and the Metal twins of this branch's other tests
  (`cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl --lib -- gpu_unreached_tests gpu_multiway gpu_dead_rivers_tests`,
  the last on a checkout with `origin/theta-dead-rivers-gpu` merged).
- The dead-card tests on this branch itself (they live on `theta-dead-rivers-gpu`; run on a scratch merge, as asked).

## Pods and cost

| pod | GPU | minutes | cost | note |
|---|---|---|---|---|
| 8jyhdwau2bx1vn | A40 secure $0.59/h | 16 | $0.157 | killed by the launcher after 15 min "no health result": `runpod.sh logs` could not read the log (a closed config fd); the pod was probably fine |
| jn2nc1qh0fvrq4 | A40 secure $0.59/h | 12 | $0.118 | the run above |

Total $0.275 (rate x minutes; the ledger rows are in `results/gpu_cloud/ledger.tsv`), under the $5 cap. Both pods were
confirmed gone (`runpod.sh gone`: 404) and my watchdogs stopped. Two other `theta-bench-*` pods (not started by this task)
were running on the account when I finished; I did not touch them. Before this task the community 4090 and the L4 had no
stock ("no longer any instances available"). `runpod.sh` fixes made on the way (patch from `THETA_PATCH_B64_FILE`, request
body and patch as files instead of arguments, `logs` key fix, results folder name `gpu_twins_cloud_*`) are in this branch.

## Independent review (2026-12-23)

Reviewed at 14528d312 (only what it adds to `theta-multiway-zero-reach`) by a session that did not write it.

- **Kernel selection:** `family()` behaves as before; the new functions only take the build facts as arguments. The test fails if a Mac
  build ever defaults to CubeCL.
- **`gpu.rs`:** the pointer and size moved out of the `unsafe` block, the same call with the same values; one unsafe site as before.
- **Warnings:** type-checked for `aarch64-apple-darwin` with `gpu,gpu-cubecl,gpu-cubecl-metal`, tests and examples included: no error, and
  none of the 11 "never read" warnings (a branch without this fix has them).
- **Results:** the raw logs agree with the table: CUDA 19 of 19; Vulkan 18 of 19, of which the 3-way tests were refused, not run.
- **`runpod.sh`:** the changes do what they say. Fixed here: `fetch` refused the results folder of `reference_cubecl.sh`
  (`reference_solver_cloud_*`). The same line is on `theta-reference-solver`, so the two merge without a conflict (checked).
- Wording only: two passages that addressed a person.

- **Run again on software Vulkan** (lavapipe, `gpu_unreached_tests gpu_kernel gpu_cubecl gpu_multiway_cubecl`, no build warnings): 32 of 33
  pass, the 3-way tests refused as described. `gpu_cubecl_wgsl_bunching_matches_the_cpu_kernel` **fails on this branch alone**
  (exploitability 0.771 against 0.412). The cause is the older zero-reach base, not this branch: main's bf2605265 fixes it, and the test
  passes on this branch merged with main.

Checks: `check-arch.sh --strict` 0 violations, secret and path scans clean, merges cleanly with main, `theta-zero-reach-cubecl-fix`,
`theta-3way-nodelocks` and `theta-reference-solver`. Mac checks owed: "What I could not run" above.
