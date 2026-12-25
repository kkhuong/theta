# Vulkan on Windows in CI, then no DirectX 12 (2026-12-25)

The owner, 2026-12-25: "yes, test vulkan on windows then drop directx". Two steps. **Step 1** (this branch): the GPU suites of the job `linux-lavapipe` also run on a Windows runner, on Vulkan. **Step 2** is
only planned here, at the end. Why: WARP, the only DirectX 12 device CI has, solves kernels wrongly that every other device solves right (`gpu_merge_2026-12-24`, `gpu_visit_race_2026-12-25`).

**State: the first Windows run (51765375289, of f863b3c26) works on Vulkan.** Mesa 25.2.8 with SPIR-V, on Theta's device and on CubeCL's. 
| Job | Result |
|---|---|
| `suites` | green: 44 tests in 418 s, features together 41 s, suit twins 96 s, 3-way 100 s, reference solver 89 s |
| `solves` | green: compact storage and averaging 122 s, every other solve **1,910 s of its 40 minutes**. The longest: every cut in both walks 913 s, marginal bunching 602 s |
| `program` | `postflop_solve` on the GPU agrees with the CPU; feature pairs, Monte Carlo and FGS through the API green; **one golden case failed**: `models_vault` starts the program `sqlite3`, which the job had not installed. Not a GPU fault; the job installs it now |

**Split since then**, on both systems: whole solves without bunching (393 s in that run), with bunching (724 s), every cut in both walks (456 s), the same with bunching (456 s). The last two were one test and are two now. On Linux the one step of all took 13 to
40 minutes, by the runner; it is five steps. The table of steps below is of the first run.

The runner is elevated, as expected: the loader ignored `VK_DRIVER_FILES`, and the registry entry served.

## The list, written before the first edit

| What it touches | What could go wrong without an error | What notices |
|---|---|---|
| Theta's own device choice (`cubecl_device::device`) | DX12 or another adapter taken | `WGPU_BACKEND=vulkan`, `THETA_GPU_ADAPTER=llvmpipe`: that device or an error, and an error fails under `THETA_GPU_TEST=1`; no CUDA in the build |
| **CubeCL's own choice**: the `gpu_cubecl_wgpu_*` tests take CubeCL's default device, which reads neither variable and tries Vulkan, DX12, OpenGL | Vulkan finds nothing, the tests run on WARP with WGSL and pass (on Windows the WGSL check was off) | `THETA_GPU_TEST_DEVICE`, new: another device fails (`gpu_check::on_the_wanted_device`) |
| **Tests that skip without a device**: `gpu_multiway_cubecl::test_clients` (3-way, double-float, reference solver) printed the error and passed, `THETA_GPU_TEST=1` or not | a green job that ran nothing. It happened: on 2026-12-25 (run 51745036505) WARP's job had "Not enough memory left: skipped" six times | with `THETA_GPU_TEST_DEVICE` set a missing device fails. Set for Linux too; not for WARP, which goes |
| The loader in an elevated process ignores `VK_DRIVER_FILES` | no adapter, or another driver | the driver is in the registry as well; the loader's own log is printed |
| A `vulkan-1.dll` in System32 comes before ours | another loader version | printed |
| A filter that matches no test | "ok, 0 passed" | `scripts/ci-gpu-tests.sh` fails |
| A crash ends the process | the tests behind it are not run, and nobody knows whether they pass | the script then runs each test of the group alone |
| Another Mesa than on Linux | a difference blamed on Windows | the same version, 25.2.8, on both |
| Players, payoffs, storage, kernels, saves, readers | none is touched: tests, CI and docs only | |

## What the job does

`gpu cubecl windows-lavapipe`, three jobs side by side on `windows-2025` (`gpu.yml`, `cubecl-windows-vulkan`):

| Job | Steps (limit in minutes) | On Linux |
|---|---|---|
| `solves` | compact storage and averaging (40); every other whole solve (40) | 8 and 8 min |
| `suites` | kernel classes, locks, faults, dead-card rivers, router, bounds (40); features together (15); suit twins (15); 3-way (30); reference solver (20) | 7, 1, 2, 2 and 1 min |
| `program` | `postflop_solve` with device gpu against the CPU, the build included (35); the API's tests built (35) and run (30) | 4 and 5 min |

Linux times: run 51745036505, the slowest of four (the first step took 13 to 23 minutes there, as one). A runner 2.5 times slower stays under 25 minutes a step.

Before them each job fetches the driver and the loader, builds, and runs `gpu_cubecl_the_adapters_and_the_device`: it prints every Vulkan and DX12 adapter with its driver, Theta's device with its limits, and CubeCL's, and fails unless
both are llvmpipe with SPIR-V. Nothing else runs then. A later step that fails does not stop the ones behind it.

**Where the files come from** (`scripts/ci-lavapipe-windows.sh`; both hashes compared with a download here):

| File | Publisher | Pin |
|---|---|---|
| `vulkan_lvp.dll`, its ICD file | `mesa3d-25.2.8-release-msvc.7z` of github.com/pal1000/mesa-dist-win, a project of one maintainer. **Not Mesa**: Mesa publishes no binaries (docs.mesa3d.org/precompiled.html). wgpu's own CI takes its Windows lavapipe from there. The DLL is not signed | SHA-256 `e47cfe0b...72dc02`, as the release page states |
| `vulkan-1.dll`, `vulkaninfo.exe` | LunarG, runtime components 1.4.370.0. The runner image lists no Vulkan | SHA-256 `c6da9e9a...9dd82f`, as vulkan.lunarg.com/sdk/files.json states |

The DLL runs on a throwaway runner with a read-only token; nothing of it goes into a build or a release.

**The control** is `linux-lavapipe`: Ubuntu's Mesa is 25.2.8 too (25.2.8-0ubuntu0.24.04.5 in that run). The compiler inside is not the same: LLVM 21.1.7 on Windows, 20.1.2 on Linux. When Ubuntu moves on, the pin has to follow.

## What it leaves out

- As on Linux: the `medium` spots (one board per kind of chance node, no solved dead-card flop), and the **3-way kernels' solves**: lavapipe fails the double-float probe, so only the plan, the proofs, the router and the refusal run.
- The preflop Monte Carlo and FGS kernels' own suites (job `gpu preflop mc (lavapipe)`, Linux only). Their paths through the API do run here (`preflop_mc_gpu`, `fgs_gpu`). **Before step 2 they should run on Windows too.**
- `setup.ps1`: `setup.yml` still tests it on WARP (step 2).
- Real cards on Windows: none, as before. CI shows that Windows, the loader, wgpu, CubeCL and our code work together, not that an NVIDIA, AMD or Intel driver does.

## Reading the first run

| Line | Meaning |
|---|---|
| `Loader is running with elevated permissions. Environment variable ... will be ignored` | expected if the runner is elevated: the registry entry serves |
| `ADAPTER ...`, `THETA ...`, `CubeCL runtime ...` | what is there, what Theta takes, what CubeCL takes |
| `GROUP exit ...` | a group's result, tests passed and seconds |
| `ALONE ...` | only after a crash: each test in its own process, with Windows' exit code |

One guess to check first if a kernel crashes with `0xC00000FD` (stack overflow): lavapipe compiles in a thread of its own, and Windows gives such a thread 1 MB where Linux gives 8. That would be Mesa on Windows, not a kernel. Not seen, only expected.

If values are wrong on Windows and right on Linux, no kernel is changed before it is known whether Mesa, CubeCL or Theta is at fault: the same test on both, then the same LLVM.

## Checked without Windows

- `cargo check` of theta-postflop with its tests (`gpu-cubecl,reference`): passes. The changed tests have **not been run**; the Linux job runs them first.
- `gpu.yml`: actionlint and a YAML parser, every script block through `bash -n`. The parser found one real error (`reference:: ` read as a key), fixed.
- The download script up to the registry step, on Linux; with one digit of a hash changed it stops.
- The test script against a made-up `cargo`: passed, no test, failed, build error, crash with a hang and an ignored test.
- The three steps of the split cover the 54 tests of the Linux step once each (2, 9 and 43, counted from that run's log).
- `check-arch.sh --strict`, `check-windows.sh`: 0 findings.

# Step 2, the plan: no DirectX 12

**Done the same day, without waiting for the condition below** (the owner): `drop_dx12_2026-12-25`. The plan is kept as it was written; its line numbers are of f863b3c26.

**When:** the three Windows jobs green twice, and the Monte Carlo and FGS suites on Windows Vulkan too.

**What a user loses is less than it looks.** Read from `pick_adapter` and what follows it (`cubecl_device.rs:58-117`, `189-216`): Theta picks one adapter, and an error on it is final. On a card that has both, Vulkan is picked, and a Vulkan driver that is
too old is refused **without trying DX12**. So DX12 runs today only where the best kind of adapter has no Vulkan at all.

| Windows machine | Today | After |
|---|---|---|
| NVIDIA, AMD, Intel with Vulkan 1.2 and what SPIR-V needs | Vulkan | the same |
| Vulkan older than that | refused with the reason (`NO_SPIRV`), CPU | the same |
| A driver without Vulkan (Intel before Skylake, by 2016 reports; cards without a vendor driver) | DX12, if the driver has it | CPU, with the reason |
| Laptop: discrete card with DX12 only, integrated GPU with Vulkan | the discrete one, on DX12 | **the integrated one, on Vulkan, without a word**. The note should name the card passed over |
| Windows on ARM (Adreno) | Vulkan or DX12, whichever the driver has; never tried | Vulkan if it has 1.2, else CPU. Never tried, and which drivers do is not looked up |
| Remote desktop | the card's Vulkan if the session shows it, else DX12 or WARP | Vulkan or CPU. **Not known** whether each vendor's Vulkan shows up in a session: ask a user or try one |
| VM without a GPU | WARP, only when `device: "gpu"` asks; `auto` never | CPU, with the reason |
| VM with a shared GPU (GPU-PV) | DX12, or the vendor's Vulkan | Vulkan if the guest has it, else CPU. Not known |

`auto` picks a GPU only where `theta tune` measured it faster, so for most of these the change is a sentence, not a speed.

## What goes, in order

**1. The device** (`crates/theta-runtime/src/cubecl_device.rs`)
- `:187` ask wgpu for Vulkan only. `Backends::from_env()` stays as a check: `WGPU_BACKEND=dx12` must be **an error that says DX12 is gone and what to do**. Today it would become "no adapter", which sends people to their driver.
- `:58-117` the rule: `dx12` out of the rank (`:96`) and the filter (`:107`); messages `:71`, `:114`, `:215`. A named adapter that only DX12 has: say so.
- `:205-214` the DX12 device, and `plain_if_refused` (`:150-164`) with its test (`:639`): only DX12 calls it. `WGPU_F64` stays, for Vulkan.
- `:128-137`, `:222` `compiled_as_offered` loses its flag: SPIR-V or an error. Label `wgpu-dx12` goes (`:230`); **`wgpu-vulkan-spirv` keeps its name**, tuning files hold it.
- `:521-530` keep `warp` and `basic render` in the list of software names: harmless.

**2. WGSL's last user.** After 1 no solve runs WGSL. Left: the comparisons `examples/cubecl_bench.rs:178` (`cc_wgsl`) and `examples/vulkan_ab.rs`, and the measurement at `gpu_cubecl/tests/mod.rs` (`which_checked_launches_check`). Proposal: remove `vulkan_ab.rs`
and `cc_wgsl`; their results are in `no_wgsl_2026-12-24`. The WGSL compiler and wgpu's DX12 code **stay in the binary**: they are CubeCL's and wgpu's, and cannot be switched off from here. The `fixed` arithmetic in FGS
(`fgs/gpu/cubecl_backend.rs:41`, `:1305-1311`) stays: Vulkan needs it as well.

**3. WARP's special cases** (`crates/theta-postflop/src/gpu_cubecl.rs`): `is_warp` (`:2030`), locks (`:2065-2071`), bunching (`:2027`, `:2074-2081`), 16-bit (`:2082-2087`), cache (`:2120`), split sums (`:2134-2137`), `flat` (`:2155`). No kernel changes, so no measurement of speed is owed.
Before `:2155` goes: `busy` alone must still pick `flat` for large trees.

**4. Tests**
- `gpu_or_skip` and `client::<WgpuRuntime>()` in `gpu_cubecl/tests/` take CubeCL's choice of device, not Theta's. **Move them to `wgpu_client_minimal()`**: else the tests can still run on DX12 when users cannot. `mod.rs:119` loses `cfg!(windows)`.
- WARP's branches: `tests/mod.rs:22-46` (the rule's cases), `tests/readback.rs:33-38, 51, 75`, `tests/solves.rs:182-187, 250-261, 423-431, 470, 606-633, 857, 982, 1012`, the diagnostic `solves.rs:1153` (`WARP_CASE`),
  `gpu_multiway_cubecl.rs:2210-2222, 2317, 2375, 2570`, `gpu_multiway_route.rs:283`, `gpu_kernel.rs:902-907`.
- `THETA_GPU_TEST_SPOTS=small` was WARP's. `scripts/gpu-cloud/bench_gpu.sh:183` uses it for its quick mode: keep the value, change its description (`gpu_check.rs:54`, and the comments that say "CI's WARP").

**5. CI**: `gpu.yml:46` (`windows-warp`), its DXC step (`:66`) and WARP diagnostic (`:77-97`); the comments. `setup.yml:91` and `:122`: the real setup on Windows with `ci-lavapipe-windows.sh`, and no `dxcompiler.dll` expected. The rust-cache key `gpu-cubecl-windows-warp`, which the new jobs borrow
(`gpu.yml:181`), then needs a job that saves it.

**6. Setup** (`scripts/setup.ps1`): DXC's constants (`:33-42`), `Setup-Dxc` (`:146-187`) and its calls (`:242-243`), `-DxcDir` and what `-DepsOnly` is left for, texts `:2, :8, :14-22, :92, :265, :273`. New: after the build say when Vulkan is missing or too old, and that the vendor's driver, not Windows
Update's, brings it. DLLs that an earlier setup put next to `theta.exe` (`dxcompiler.dll`, `dxil.dll`, `dxc-LICENSE-*`) do no harm; setup may remove exactly those whose hash it knows. `NOTICE:34-41` goes when DXC does.

**7. Messages and names**: `theta-study/src/spots/device.rs:313` ("no DX12 or Vulkan adapter"), `spots/engine.rs:777, 813`, `gpu_kernel.rs:143` (the `wgsl` error offers DX12), `gpu_multiway_route.rs:95` (`cubecl-dx12`), `theta-runtime/src/device.rs:187`,
`theta-api/src/nash/schemas.rs:243` (then `docs/operations.md` and the golden `theta-cli/tests/golden/ops_json.txt` again).

**8. Docs**: `README.md:60`, `docs/PLATFORMS.md:26, 41, 70, 666, 673-678, 696-697, 713, 749, 765, 769, 814, 912, 917-918, 1021`, `docs/USAGE.md:226, 244, 1545, 1555, 2479`, `docs/ROADMAP.md:98, 118`, `docs/agents.md:480, 712`, `CLAUDE.md:35`, `theta-postflop/README.md:485, 492`,
the solver guide (`docs/guide/theta_solver.tex:1184, 1922, 1936, 3173, 3220` and its PDF). `results/` stays as it was written.

## Settings people have

| What | Names DX12? | After |
|---|---|---|
| `theta tune`'s file | yes: the fingerprint holds the device ("CubeCL wgpu-dx12: ...", `theta-api/src/tune.rs:129`) | the device differs, the file counts as stale, and it is measured again. To be shown by a test like `a_tuning_file_of_the_wgsl_route_is_not_trusted` (`tune.rs:976`) |
| Device choices in that file | no: `cpu`, `gpu`, `gpu:<kernel>`, `both` (`theta-runtime/src/device.rs:248-330`) | nothing to do |
| `THETA_CUBECL_RUNTIME` | no: `cuda`, `wgpu`, `metal`. `dx12` is an error already | `wgpu` means Vulkan; the error lists the names |
| `WGPU_BACKEND=dx12`, `WGPU_DX12_COMPILER` | yes | the first: the error of point 1. The second: nothing reads it |
| Saved solves and the cache | an answer's `run.gpu_kernel_note` can say `wgpu-dx12`; it is text about the past | still opens. **An answer DX12 computed can still come from the cache**: not known to be wrong, but never tested on a real card. Proposal: leave it |

## Preflop on DX12

- **Monte Carlo** (`mc_gpu/cubecl_backend.rs:1-20`) takes `cubecl_device::device`, so it follows point 1 with no change of its own. Texts: `mc_gpu.rs:508`, `USAGE.md:226`.
- **FGS** (`fgs/gpu.rs:418`, `fgs/gpu/cubecl_backend.rs:909-914`): the same device; f64 where the device has it, else double-float. DX12 cards with f64 lose nothing on Vulkan if the driver has `shaderFloat64`, else FGS runs in double-float, behind the check it
  makes before its first solve (`fgs/gpu.rs:321`).
- What refuses the device today refuses it for both; with `device: "gpu"` the CPU solves and says why, with `gpu_only` it is an error. A test of `WGPU_BACKEND=dx12` on each path (postflop, 3-way, Monte Carlo, FGS) belongs to step 2.

## For the owner

1. The laptop case: Vulkan on the integrated GPU, or the CPU, when the better card has DX12 only? Proposed: the integrated GPU, named in the note; `auto` measures it anyway.
2. One real Windows machine per vendor, once, before or soon after: `theta tune --quick` and the kernel's tests on Vulkan. CI cannot replace it.
