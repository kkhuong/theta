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

wgpu is still asked **which cards** DirectX 12 sees, for one purpose: to name the card that has no Vulkan driver. (To list them wgpu opens each for a moment; Theta makes no device on it and runs nothing.) `THETA_GPU_TEST_SPOTS=small` stays: `bench_gpu.sh`'s quick mode uses it.

## What a user sees

| Machine or setting | Now |
|---|---|
| A card with Vulkan 1.2 or later | as before |
| The only card has no Vulkan driver, or too old a one | CPU: "NVIDIA GeForce GTX 480: no Vulkan driver here offers it. Theta's GPU kernels need Vulkan 1.2 or later: update the graphics driver (from the card's maker)". `gpu_only`: an error with these words |
| That card beside an integrated GPU with Vulkan | the integrated one; the note and stderr say "not on NVIDIA ...: no Vulkan driver here offers it", and the same advice. `auto` uses it only where `theta tune` measured it faster than the CPU |
| The same, but `THETA_GPU_ADAPTER` names the card | that card or the error, never another |
| Only software adapters beside such a card | CPU and the reason. (`THETA_GPU_FALLBACK=1` still takes the software one) |
| `WGPU_BACKEND=dx12` | "WGPU_BACKEND=dx12: Theta runs on Vulkan and no longer on DirectX 12. Unset WGPU_BACKEND. ..." |
| `THETA_CUBECL_RUNTIME=dx12` | an error with the runtimes there are |
| A tuning file from DirectX 12 | measured again |
| `setup.ps1` | looks for `vulkan-1.dll` and, where the driver brought `vulkaninfo`, for a version of 1.2 or more; else says so. It still builds. A failed build or solve is told with its own reason; without one, the missing Vulkan is the problem named at the end, with the fix |

**Linux** has no second API that lists cards, so Theta reads the PCI bus (`sysinfo::pci_cards`: a few files in `/sys` and NVIDIA's `/proc` entry, no program started) and matches it with Vulkan's adapters by vendor and device number. So the table holds there too:
an NVIDIA card without its Vulkan driver beside Mesa's llvmpipe is an error with the package to install, where llvmpipe used to solve. The package is named only where a driver is missing; a driver that is too old, a device that failed or a wrong setting is told as it is.

**Not known**: a card on another bus (some ARM boards) is not seen; a container sees its host's cards, also one it was not given; whether Vulkan does not list a card for want of a driver, because the driver does not start, or because the user may not open the
device. What is integrated is a guess there: an Intel GPU on bus 0 is, everything else counts as a card. A machine without any card still runs `gpu` on a software adapter; `auto` never does.

One change beyond DirectX: **a card whose Vulkan is too old is now passed over for an integrated GPU too**, on Linux as well. Before, that was an error and the CPU solved. The two cases would otherwise differ for no reason a user could see.

## Checked

- **Run here**: the adapter rule, the reasons, the `WGPU_BACKEND` refusal and the message for a card without Vulkan: the same functions with the cards of a made-up PCI bus, and their 8 tests, taken out of the crates into a file of their own and run. `setup.ps1`: parsed by PowerShell 7.4 on Linux; its Vulkan
  check run on six made-up machines, five of them the step `setup.yml` runs, and which reason its summary gives in five cases.
- **Type-checked only**: theta-runtime, theta-postflop, theta-study with `gpu-cubecl` and their tests; theta-api and the Mac build before the reader's fixes.
- **In CI since the fixes**: `cubecl_device`'s tests in the Linux and the Windows job (they sit behind the feature `cubecl`, and no job ran them).
- **Not run**: every test in its crate, the solves on software Vulkan after this change, the goldens (`ops_json` and `docs/operations.md` were edited by hand, two phrases each: record them again at the merge), the new `WGPU_BACKEND=dx12` step, `setup.ps1` as a whole, Windows PowerShell 5.1, CUDA.
- No real Windows card, as before.

## Left as it was

- The solver guide still describes the hand-written WGSL kernel, now with the date it was retired; DirectX 12 and WARP are out of the text, and the PDF is built again (`scripts/build-pdfs.sh`, tectonic 0.15). It also picks up the section on 3-way GPU solves, which the text had
  and the old PDF lacked.
- Older entries in `docs/ROADMAP.md`, and `results/`: they tell what was done then.
- Windows on ARM, remote desktop and shared GPUs in a VM: which of them show a usable Vulkan is not known. Without one they solve on the CPU and say why.
