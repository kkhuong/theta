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

## Fixes after the review and public CI (branch `theta-gpu-merge-fixes`)

Written before the first edit (the owner's standing order):

| Change | What else it touches | Written twice | Could go wrong silently | What must not change | Which test notices |
|---|---|---|---|---|---|
| FGS by sampling under `gpu_only` (the CI failure) | `nash` with either engine, FGS only; `load` and sessions have no `device` | two devices in one call: the future hands (`preflop.fgs`), then the deals (`preflop.mc`) | the hands on the CPU while the answer says "gpu" | the route: `gpu_only` is for the whole call (docs/USAGE.md) | `preflop_mc_gpu`, with and without a GPU build |
| The two-hand terminals' guard for Metal too | every plan: Metal, CubeCL, tests; none on the CPU | `term` (Metal) and `term2` (CubeCL) both read one opponent's class | a payoff of both opponents, valued by one of them | sound games are planned as before, tournament payoffs too | a payoff table broken on purpose is refused by `build_with` |
| The bounds proof for Metal | the plan's part of `gpu_multiway_cubecl::bounds` serves both; each backend proves its own tables | table sizes: `room`, the shader, the proof | a check lost in the move; a length compared with itself | CubeCL refuses what it refused | its tests, untouched; Metal's with the shader's lengths by hand |
| CI's filters, the A/B script, docs, `unproven_refusal` | nothing at run time | the variables' defaults: code, script, METAL.md | a filter that matches no test passes | | the step's own test count |
| WARP walks with `flat`, refuses bunching (public CI, below) | the 2-way CubeCL kernel on that one adapter; no other device | the two walks (`visit`, `flat`) | wrong values from a driver, no error | every other device's kernel | the bunching suite, not refused in tests; the reference's river |

- **The CI failure was the test's, not a lost route.** The test asked for `gpu_only` with a stand-in for the Monte Carlo device alone. With `theta-fgs-gpu`, FGS's future hands
  are a GPU part of their own, and `gpu_only` is about the whole call (docs/USAGE.md). `gpu` still deals every hand on the device. Every build with one of the two kernels has the other, but a
  device that fails FGS's start-up check, or `THETA_FGS=classic`, now makes `gpu_only` an error where main dealt on the GPU and said nothing of the future hands.
- **`gpu_only` sends FGS's small batches to the device too.** The size a batch needs (64 hands per CPU thread) is about speed, and `gpu_only` left smaller ones on the CPU. The kernel is tested on batches of any size
  (its tests ask for 1 hand). `gpu`, `auto` and what `theta tune` times keep the size. A small hand under `gpu_only` may be slower than before.
- **Native Metal's 3-way launches are proven** as CubeCL's are: `gpu_multiway_plan::bounds::check` for the plan's tables (moved, not changed), `metal` for the rank rows, the hands' order (which only
  Metal reads by position) and the table sizes. Host-tested here; **no Mac has run it**. Still unproven there: that the shader computes only the indices the proof assumes (read by eye, as for CubeCL).
- **The guard against a two-hand payoff that depends on both opponents** is in `build_with` now: Metal had none and would have valued it by one of them.

## DirectX 12: bunching gave other values at another cut (public CI 51682112225, Windows, WARP)

**What failed.** Exact bunching on a river, units 1 against units 6: 3,656 of 3,920 words, relative 1.94. Not rounding: 20 iterations on the CPU and on software Vulkan part by 8e-4 at most. The
solver's own cut (5 units) agreed with the CPU on the same machine. The same job then hung in `every_gpu_kernel_against_the_reference` on its **first, plain river** (34 minutes; 2.7 s before the
merge), so it is not about bunching. **Corrected 2026-12-25** (this file first blamed the 4-level kernel for the wrong values): the Windows run of these fixes put every kernel against the CPU by itself, on the
runner's WARP and on Microsoft's newer one, with the same result. **Wrong: `visit` with 5 levels** (bunching at units 1 and 48; the plain river at 5). **Hangs: `visit` with 4 levels** on the plain river;
the 4-level bunched kernel (units 6) is right. Every `flat` kernel is right, and so is `visit` once workgroup memory is filled first.

| Suspect | Test here | Result |
|---|---|---|
| Our kernel or plan | the bounds proof; software Vulkan (SPIR-V); CUDA (RTX 4090, the same test body, units 1 / 6 / 48) | right, the same bits at every cut |
| Memory read before it is written | workgroup memory filled with 1e30 first, 4 cuts, both walks, both storages | the same bits |
| A missing barrier | read by hand; since 2026-12-25 also by a checker that runs the kernel's DXIL thread by thread in several orders | none in either kernel. One in the 8-bit and 16-bit rows, which these kernels do not have: fixed (`results/gpu_visit_race_2026-12-25`) |
| CubeCL's WGSL | the same WGSL on software Vulkan (a temporary build) | the same bits at every cut; 0 of 3,920 words differ |
| DXC (1.8.2502.8, CI's release, under Wine) on naga's HLSL | the hanging kernel compiles in 4 s; 3, 4 and 5 levels against each other | per level the same 450 instructions, constants included; run on the host, that DXIL gives software Vulkan's values |
| WARP | cannot run here | **what is left**: its own compiler from DXIL. It has failed before on cached records, 16-bit rows, locks with reduced trees and double-float |

So: most likely WARP, not proven (the runner's own DXC output has not been compared with ours). The cases are in `gpu.yml` ("What WARP makes of each kernel", on `gpu/**` only): 48 cases, each a process of its own against the CPU, with the runner's WARP
and with Microsoft's newer one (the same DXIL, another WARP). **Vulkan, CUDA and Metal** use other compilers from the same source and passed the cuts test (Metal: the bunching test is owed on a Mac at this commit).
A real DX12 card gets the same DXIL through its own driver; none was ever tried.

**Can a product solve meet it?** Yes. No solve asks for units by number, but the cut always follows the tree, and the plain river that hung used the solver's own cut of 2. Small trees took `visit` on every
device; from 320 terminals on DX12 the walk is `flat`. Reaching WARP takes a Windows machine with no other adapter (or `THETA_GPU_FALLBACK=1`) and `device: "gpu"` or `"gpu_only"`; `auto` never picks a
software adapter.

**Now:** WARP walks with `flat` always, and refuses exact bunching (the CPU solves and says why; `gpu_only` is an error) until a Windows run is green. The tests are not refused, so that run decides.

**For the owner: keep DirectX 12 or drop it for real solves?**

| | Keep | Drop (Vulkan or CUDA, else the CPU) |
|---|---|---|
| Who it serves | Windows with a GPU driver without Vulkan 1.2: virtual machines, remote desktops, very old drivers. NVIDIA, AMD and Intel ship Vulkan, and Theta prefers it on the same card | those machines solve on the CPU, with the reason |
| Quality | no real DX12 card ever tested; six special cases for WARP in `gpu_cubecl.rs` (locks, 16-bit, cache, split sums, `flat`, bunching) | the special cases, WGSL, DXC in `setup.ps1` and the WGSL route go |
| CI | the Windows job took 28 minutes, and now hangs or fails on WARP's faults | Mesa's lavapipe for Windows (Vulkan) could test the code Windows users run; not tried |

Recommended: drop it for real solves once lavapipe runs on the Windows runner; until then keep the job, with DX12 for tests only.

**Checked with these fixes** (Linux, software Vulkan): theta-postflop's 3-way modules 44 passed, bounds, cuts, bunching and router 32; theta-preflop FGS and Monte Carlo 64 (a CPU build); theta-api's FGS, Monte Carlo and
feature pairs in a CPU build 33 and in a CubeCL build 19, with tournament payoffs 4. macOS and CUDA type-checked with their tests. Not run: Metal, CUDA, Windows, the whole workspace.

## Owed after these fixes

- **Mac**: `scripts/check-mac-gpu.sh`, then `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu --lib -- gpu_multiway gpu3_ --test-threads 1` (the proof before Metal's launches, tournament payoffs included).
- **CUDA**: no kernel, buffer or plan table changed (two host checks moved). Worth a run: theta-api `fgs_gpu` and `preflop_mc_gpu`, for small FGS batches under `gpu_only`. The Mac too: `--test fgs_gpu --test preflop_mc_gpu` with feature `gpu`.
- **Windows**: a `gpu/**` run of this commit.

# On merge 4 (2026-12-25, branch `theta-merge-20261225-gpu`)

`theta-merge-20261224f` with `theta-gpu-merge-fixes` face9bff, then the 3-way tournament bunching of `theta-3way-icm-bunching-review` 5a21516c. Merge 4 makes marginal bunching the default wherever
the folds are known, so a kernel that does not read the weights is wrong **on an ordinary solve**, not on an option.

## The list, written before the first edit

| What meets | Git conflict | Written twice | Silently wrong if missed | What notices |
|---|---|---|---|---|
| Marginal weights and CubeCL's second walk (`flat.rs`) | none | the terminal branch of `visit` and of `visit_flat` | `flat` runs on every tree from 320 terminals on: solved with random folds | `cut_and_flat_keep_the_bits` with marginal cases; `marginal_suite` in both walks against the CPU |
| Marginal weights and the tiers (CubeCL, Metal): terminals inside upper walks, leaves that are terminals | none | `nodes` and `topt` hold copies of a terminal's record | a block number (`roff`) lost, or a leaf's ordinal taken for one | the bounds proof on tiered cuts; the bits at every cut |
| Rows rounded up to the workgroup (`PlanOptions::row`) and blocks of `n0 + n1` weights | none | `ooff` / `toff` (hands) against `maxh` (rows) | player 1's weights read `maxh` on instead of `n0` | unequal ranges in `bunching_spots`; the proof counts hands |
| 3-way: terminals at once (`fused`), twins, `pairs`, each with ranges of its own in `list`; weights by list entry (`tbd`) | none | `tpay`, `tctx`, `tbd` | a range without its blocks reads board 0 | `tbd` is made from the whole finished `list`; a fused run with bunching against by depth |
| `pairs` and the weights | none after merge 1 | `term`, `term2`, `pairs`, in Metal and CubeCL | ICM 4.5e-2 off a terminal; CubeCL reads the packed board as the river | refused in merge 1; then the review branch's terminal tests and planted faults |
| The proofs (2-way, 3-way) and the weights' buffers | text only | `bounds.rs` of the plan, of Metal, of CubeCL | on SPIR-V, CUDA and Metal a read past the end is silent | each table broken by one entry must be refused |
| `utab` and `ptab` carry the weights behind the payoffs (CubeCL) | yes | the lengths in the plan and in the buffer | a proof of the plan's length says nothing of the packed words | the proof takes the packed context and both lengths |
| The averaging factor (t^4) | text only | CubeCL, Metal breadth-first, Metal subtree, 3-way `discounts` | t^2 with no error | averaging tests against the CPU; no `r * r` left (grep) |
| Exact bunching writes the tree out, marginal keeps it reduced | text only | the constructor, `plan_bounds::built`, theta-study's memory count | the marginal solve twice as slow, or a proof of another tree | `Shape::mr` asserted in `marginal_suite` |
| Split sums: off for exact bunching only | text only | CubeCL, Metal | f32 sums on every default solve | the run's note; `split` asserted in the cuts test |
| WARP | none | the reason's text | wrong values from its compiler | any bunching refused there, tests decide on a Windows run |
| Payoffs count from losing the pot; their zero comes back in every readout | none | `add_back` 2-way and 3-way | EVs off by a constant | terminal tests against `x - add_back`; EVs under ICM with bunching |
| `auto` keeps tournament payoffs on the CPU | none | the router, the API's text | a default changed without the owner | `auto_keeps_tournament_payoffs_on_the_cpu` |
| WGSL tests of merge 4, no WGSL on Vulkan here | text only | test names | a test of a compiler that is gone | they run on wgpu's SPIR-V, one name per runtime |
| Texts: what a device refuses | yes | schema, operations.md, USAGE, PLATFORMS, golden | the docs name a refusal that is gone | check-docs, the golden |
| `bunching_is_never_solved_without_its_weights` asks for refusals | none | | deleted because it fails | its successor proves the weights are used where no route refuses |

## How each was settled

- **The two walks** value a terminal in one function, `terminal` in `gpu_cubecl.rs`: exact matrices, marginal weights or the plain sweep. `visit` and `flat` differ in the order of the walk only.
- **Tiers and rounded rows** needed no code: a terminal's block number is copied with its record, a leaf is read before its kind is looked at, and the blocks are counted in hands. The cuts test shows it (tiers of one or two terminals).
- **`pairs`** was refused with bunching in the first merge's commit, so that no commit of this branch answers wrongly; the second brings the kernel and takes the refusal out.
- **The 3-way proof** covers the weights for Metal and CubeCL (whole blocks, every terminal's and every pair's block), then for CubeCL the packed boards and both buffers' uploaded lengths.
- **The 3-way test spots had payoffs of their own**: whole equities, which no solve has had since payoffs are counted from losing the pot. They would have passed on a payoff nobody plays. They use `PayoffModel::new` now, and the count
  with the folded hands dealt out takes the same zero off (`add_back`), so `IcmNet` and `MttNet` are gone.
- **Refusal tests** became proofs that the weights are used: `bunching_is_never_solved_without_its_weights` (the router and the kernel) and `tournament_payoffs_with_bunching_are_never_solved_without_the_weights` (the operation).
- **WARP** refuses any bunching, in tests too, before it refuses 16-bit storage. The diagnostic `one_kernel_against_the_cpu` alone gets past it (`WARP_CASE`).
- **Averaging**: every kernel takes the host's factor (`averaging::factor`, or 3-way `discounts`); no `r * r` is left in one.
- **Golden `ops_json`**: three texts, each a device's: `nash` names FGS on the GPU; `postflop_solve` and `postflop_solve_multiway` with 3 players name tournament payoffs, bunching and NVIDIA cards.
- **Two lines of the FGS tests** start a C++ compiler; merge 4's Windows check had not seen them. They say now what happens there.
- **After the independent reading** (7c0e5a2c, READY): a kernel that broke is not taken for one that refused (`gpu_failure`, `gpu_only`); the same proof 2-way through the operation (`default_bunching_is_never_solved_without_its_weights`) and on Metal's
  3-way route; on WARP the 3-way tests in f32 assert the refusal; a broken block is refused by the breadth-first proof; the cuts test asserts that marginal weights keep the split sums.

## Checked on merge 4

Linux, 4 cores shared with other work, software Vulkan (lavapipe, SPIR-V), `fast-test`:

| Tests | Result |
|---|---|
| `cut_and_flat_keep_the_bits`, 33 cases, 12 of them marginal bunching (every storage, a reduced turn, ICM, a nodelock; dead-card rivers, a nodelock and t^4 together) | passed |
| Marginal bunching against the CPU: 17 spots, every storage, two flops | passed |
| The bounds proofs, 2-way and 3-way, with every broken entry; terminals at once with bunching in chips, under ICM and bounties | passed |
| 3-way `pairs` with bunching in compensated f32: terminals, planted weights, solves, steps | passed |
| Metal's 3-way shader as C++ (`../3way_icm_gpu_2026-12-24/metal_as_cpp/run.sh`) | 2.4e-7 with bunching in double-float (bar 1e-6), 4.4e-7 in f32 (bar 3e-5) |
| theta-api in a CubeCL build: 3-way payoffs 6, the count of dealt hands 2, bunching 38 in three files, goldens 8, features together 4, FGS 3, Monte Carlo 12, device 8, `gpu` 3 | passed |
| The router and the kernel with the weights | ICM 6.6e-5 from the CPU (1.5e-2 without the weights), chips 6.2e-6 (9.0e-2) |
| 2-way through the operation, a river, distance of the EVs from the CPU's | f32 0.000001, 16 bits 0.00005, compact 0.042; without the weights 0.43, 0.43 and 1.1 |
| macOS (`check-mac-gpu.sh --type-check`) and CUDA type checks, clippy, check-arch --strict, check-docs, check-windows, path and secret scans | passed |

**To know:** a test program started by hand needs the variables of `.cargo/config.toml`. Without `THETA_CACHE=off` four Monte Carlo tests failed here: they got saved answers.

## Owed on merge 4

- **The Mac**: `scripts/check-mac-gpu.sh`, then with `THETA_GPU_TEST=1`
  `cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu:: gpu_subtree gpu_split gpu_kernel gpu_check gpu_cubecl_metal gpu_multiway gpu3_ gpu_dead gpu_feature gpu_lock gpu_step --test-threads 1`
  and `cargo test --profile fast-test -p theta-api --features gpu --test gpu --test gpu_multiway_payoffs --test multiway_bunching --test device --test fgs_gpu --test preflop_mc_gpu`. New there: `tiers_keep_the_bits` with marginal bunching.
- **One NVIDIA card**, an hour: `scripts/gpu-cloud/gpu_tests_session.sh` (tests, then 16-bit and compact timings with and without the encoders' storage barrier).
- **Windows**: a public CI run.
