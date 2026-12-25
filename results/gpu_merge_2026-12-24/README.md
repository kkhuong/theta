# The GPU merge (2026-12-24)

Branch `theta-gpu-merge`, from `theta-merge-20261224d` 58f7d703f. One merge commit per branch, in the order the owner gave:

| | Branch | Commit | Resolved by |
|---|---|---|---|
| 1 | `theta-gpu-speed-metal-on` (holds `theta-gpu-speed-1224` and `theta-gpu-crossover`) | 5ad0b9ee7 | `merge/step1.py` |
| 2 | `theta-cuda-bunching-low-memory` | 9bed22204 | no conflict |
| 3 | `theta-no-wgsl` | a62889ab8 | `merge/speed_first.mjs`, `merge/hand3.py`, then the rehearsal's two `resolve.mjs` |
| 4 | `theta-preflop-kernel-bounds` (holds `theta-fgs-gpu`) | 1d89dd45d | `merge/bounds_first.mjs`, the Mac `resolve.mjs` |
| 5 | `theta-3way-icm-gpu` without its tip (a git bundle marked not to be merged) | 82733e9df | `merge/icm_first.mjs`, `merge/hand5.py` |

The rehearsal (`results/no_wgsl_2026-12-24/merge`) had another order and `theta-gpu-speed-1224` alone. The `*_first.mjs` files are its scripts with the changes this order and this
branch need; `theta-3way-icm-bunching` stays out, as there.

## Where the scripts alone would have gone wrong

- **The tuning file's fingerprint** (3): `theta-no-wgsl` moved the feature list to a function of its own; taking either side drops `gpu_kernels` and `cpu_walk`, so files measured with older code would be trusted. Both kept.
- **The device code** (3): the speed resolver put it back into theta-postflop, where the base has moved it to theta-runtime. One copy, theta-runtime's, with SPIR-V.
- **The memory limit of 3-way solves on native Metal** (5): the fallback for trees too large for terminals at once did not count the tables of tournament payoffs' pairs. `Plan3::room` counts both for the check and for the
  buffers; its test has a tournament payoff now.
- **A device error in one line** (4) met the new guards of the upload buffers: both kept.
- **The check of the 3-way suit twins' kernel**: written twice, in the speed branch and in the rehearsal. The rehearsal's is the one here (more broken tables, shared rows read once).

## t^4 averaging and `flat.rs`

**No kernel code was needed.** The averaging weight reaches the 2-way kernel as one number a pass (`gamma`, from `solver::averaging::factor` on the host), and both walks use that number:
`flat.rs` in `close`, which the first walk calls too. The merge had to keep the base's host line, on CubeCL and on Metal; the speed branch's side of the conflict still had t^2. What was missing were tests:

- `gpu_cubecl_*_averaging_matches_the_cpu`: from the CPU's own state, one iteration more gives the CPU's strategy sums, for t^2, t^3 and t^4, in both walks. On software Vulkan the gap is 0. With the
  factor fixed at t^2 it fails (0.059 against a bar of 0.00001).
- `cut_and_flat_keep_the_bits` has t^3, t^4, t^4 with 16-bit rows, and **t^4 with a nodelock and dead-card rivers together** (that combination had no GPU test).

## Checked on the merged tree

Linux, 4 cores, software Vulkan (Mesa lavapipe) with CubeCL's SPIR-V, `THETA_GPU_TEST=1`:

| Tests | Result |
|---|---|
| theta-postflop: 2-way CubeCL kernel, checks against the CPU, faults, router | 33 passed, 2 ignored |
| `cut_and_flat_keep_the_bits` (20 cases), averaging, bounds, refusals | all passed |
| dead-card rivers and features in pairs, the default walk and the loop walk forced | 11 and 11 passed |
| nodelocks, unreached lines, planner | 12 passed, 1 ignored |
| 3-way (its double-float kernel tests skip on lavapipe, as before) | 42 passed, 2 ignored |
| theta-preflop: Monte Carlo 45, FGS 24, FGS reference 5 | all passed |
| theta-api in a CubeCL build: goldens 8, device 9, features together 9, tournament payoffs 4, FGS 3, preflop GPU 16, reports 1, turn default 3, GPU 2 | all passed |
| theta-cli goldens, tuning files 3; theta-runtime | all passed |

`realize::tests::gpu_flop_solve_matches_the_cpu` was left out: it needs a buffer larger than lavapipe allows, here and before.

Macs: `cargo check` of theta-postflop, theta-preflop and theta-runtime with every GPU feature and their tests. Windows: the dependency check of `check-mac-gpu.sh` only. check-arch, the unsafe
gate (206 sites), check-docs, path and secret scans: clean. `ops_json.txt` recorded again: against the base only the texts on tournament payoffs and FGS on the GPU differ.

**3-way in compensated f32** (`THETA_GPU3_DF=0`, which the solver itself refuses; the only way to run that kernel on lavapipe): everything run passes but the two tests the rehearsal named, the pairs' suit twins with the
same 0.2022 % against 0.2000. Both stop at 40 iterations with bars meant for double-float sums, and must pass on a CUDA card. The label-tree tests are too slow there and were not finished.

### On an NVIDIA card (CUDA)

This tree exactly (ab512d46c, the public mirror's 1b96ebff), RTX 4090, driver 595.112.13, Threadripper PRO 3955WX (quota 5.1 CPUs); raw: `raw/rtx4090`, script `scripts/gpu-cloud/gpu_tests_session.sh`:

- **theta-postflop: 99 passed, 4 ignored; every CUDA test passes**, exact bunching too (it failed on main until now). One test counts as failed: `gpu_cubecl_wgpu_averaging_matches_the_cpu`, a Vulkan test on a machine
  without Vulkan, which the script's filter took in by its name (corrected); its CUDA twin passes.
- **The two 3-way tests that missed in single precision pass in double-float**: the pairs' suit twins 0.047 % EV and 0.071 % gain (bars 0.2); low_memory's twins 0.019 and 0.064 (bars 0.213 and 0.713), its full trees 0.207 and 0.638.
- theta-preflop, Monte Carlo and FGS: 74 passed, 4 ignored. theta-api, device, FGS, tournament payoffs, preflop: 31 passed.
- The speed held, ms per iteration: turn 0.403, turn_big 1.86, flop 8.30, small river 0.063 (before the merge, on another host: 0.391, 1.83, 8.18, 0.063).

Cost: $0.475 (32 minutes, ledger estimate).

## Not checked, owed

- **The Mac**: native Metal with the tiers and fused terminals on by default, now together with tournament payoffs' `pairs`. The parts ran there on their own branches.
- An independent review of these merge commits; the full workspace suite without GPU features; public CI.
- Bunching by default (`theta-bunching-default-everywhere`) is not in the base. **When it comes, the 2-way kernels' marginal bunching must go into both walks**; `cut_and_flat_keep_the_bits` needs a case for it.
