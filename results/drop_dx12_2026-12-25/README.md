# No DirectX 12 (2026-12-25)

The owner, 2026-12-25: "Just drop direct X, decision made. No need to waste time anymore". Off the Mac a GPU now means CUDA or Vulkan 1.2 and later. Why: the only DirectX 12 device ever tested was WARP, Windows' software adapter, which solves
kernels wrongly that every other device solves right (`gpu_merge_2026-12-24`, `gpu_visit_race_2026-12-25`); no real card was ever tried. The Vulkan jobs on Windows are in `vulkan_windows_2026-12-25`.

## The list, written before the first edit

| What it touches | What could go wrong without an error | What notices |
|---|---|---|
| Which card is taken | a laptop's better card is passed over and nobody is told; a software adapter stands in for a card | made-up adapter lists in `cubecl_device.rs`: the taken adapter, the note, the error |
| A card that fails for a passing reason (lost, no memory) | the solve moves to another GPU, whose speed was never measured | only a driver that is too old passes the turn on; tested |
| `WGPU_BACKEND=dx12`, set long ago | "no adapter", and people update a driver that is fine | refused by name; unit test, and `postflop_solve` in CI with `gpu` (CPU, says why) and `gpu_only` (error) |
| Tuning files measured on DirectX 12 | times of a device that is gone | the fingerprint names the device; `a_tuning_file_of_the_wgsl_route_is_not_trusted` has the case |
| Tests on CubeCL's own choice of device | they go on to DirectX 12 where users cannot, and pass | the generic tests take Theta's device (`gpu_cubecl/tests/mod.rs`, `client`) |
| WARP's special cases in the solver | `flat` goes with them, and large trees are slower everywhere | `flat` stays: from 5 terminals a multiprocessor it is the faster walk. Only "always on WARP" went |
| 2-way and 3-way, payoffs, storage, locks, bunching | none: no kernel changed | the suites on software Vulkan |
| Metal, CUDA | none meant | type check of the Mac build; CUDA is **not checked** |

## What is gone

- **The device**: DirectX 12 in the rule, its device request, the retry without f64, the label `wgpu-dx12`. WGSL had no other user: Theta's solves never run it now. (CubeCL and wgpu still contain both; that is theirs.)
- **WARP's special cases**: locked trees written out in full, any bunching refused, 16-bit refused, the cache off, split sums off, `flat` always; with them the branches in the tests and the diagnostic of 48 cases.
- **Comparisons with WGSL**: `examples/vulkan_ab.rs`, the paths `cc_wgsl` and `cc_auto` of `cubecl_bench`, a line of the bounds measurement. The numbers stay in `no_wgsl_2026-12-24`.
- **Setup**: the DXC download, its hashes, `-DxcDir`, `-DepsOnly` (it only fetched DXC), its entry in `NOTICE`.
- **CI**: `windows-warp` in `gpu.yml` and `setup.yml`. In their place: the three `windows-lavapipe` jobs, and a real `setup.ps1` run on lavapipe.

wgpu is still asked **which cards** DirectX 12 sees, for one purpose: to name the card that has no Vulkan driver. No device is made on it. `THETA_GPU_TEST_SPOTS=small` stays: `bench_gpu.sh`'s quick mode uses it.

## What a user sees

| Machine or setting | Now |
|---|---|
| A card with Vulkan 1.2 or later | as before |
| The only card has no Vulkan driver, or too old a one | CPU: "NVIDIA GeForce GTX 480 has no Vulkan driver here. Theta's GPU kernels need Vulkan 1.2 or later: update the graphics driver (from the card's maker)". `gpu_only`: an error with these words |
| That card beside an integrated GPU with Vulkan | the integrated one; the note and stderr say "not on NVIDIA ...: it has no Vulkan driver here", and the same advice. `auto` uses it only where `theta tune` measured it faster than the CPU |
| The same, but `THETA_GPU_ADAPTER` names the card | that card or the error, never another |
| Only software adapters beside such a card | CPU and the reason. (`THETA_GPU_FALLBACK=1` still takes the software one) |
| `WGPU_BACKEND=dx12` | "WGPU_BACKEND=dx12: Theta runs on Vulkan and no longer on DirectX 12. Unset WGPU_BACKEND. ..." |
| `THETA_CUBECL_RUNTIME=dx12` | an error with the runtimes there are |
| A tuning file from DirectX 12 | measured again |
| `setup.ps1` | looks for `vulkan-1.dll` and, where the driver brought `vulkaninfo`, for a version of 1.2 or more; else says so with the fix, and exits with 3. It still builds: the solve at the end is the better witness |

One change beyond DirectX: **a card whose Vulkan is too old is now passed over for an integrated GPU too**, on Linux as well. Before, that was an error and the CPU solved. The two cases would otherwise differ for no reason a user could see.

## Checked

- **Run here**: the adapter rule, the reasons, the `WGPU_BACKEND` refusal and the message for a card without Vulkan: the same functions and their 6 tests, taken out of the crates into a file of their own and run. `setup.ps1`: parsed by PowerShell 7.4 on Linux; its Vulkan
  check run on six made-up machines, five of them the step `setup.yml` runs.
- **Type-checked only**: theta-runtime, theta-postflop (tests and examples), theta-study, theta-api with `gpu-cubecl`, and the Mac build (`check-mac-gpu.sh --type-check`). Clippy: nothing new.
- **Not run**: every test in its crate, the solves on software Vulkan after this change, the goldens (`ops_json` and `docs/operations.md` were edited by hand, two phrases each), the new `WGPU_BACKEND=dx12` step, `setup.ps1` as a whole, Windows PowerShell 5.1, CUDA.
- No real Windows card, as before.

## Left as it was

- The solver guide (`docs/guide/theta_solver.tex`, its PDF) still describes the retired hand-written WGSL kernel and WARP in the past of 2026-12-19. It needs a rebuild of the PDF and is not touched here.
- Older entries in `docs/ROADMAP.md`, and `results/`: they tell what was done then.
- Windows on ARM, remote desktop and shared GPUs in a VM: which of them show a usable Vulkan is not known. Without one they solve on the CPU and say why.
