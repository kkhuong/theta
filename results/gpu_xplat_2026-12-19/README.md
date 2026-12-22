# The subtree kernel on Linux and Windows GPUs: wgpu (2026-12-19, slot b)

The decision: merge the kernels, ideally on all platforms. Slot a merges the Metal subtree-major kernel
(results/gpu_subtree_2026-12-18) as theta's `device: "gpu"` kernel on macOS; this note is the same kernel for NVIDIA,
AMD and Intel GPUs on Linux and Windows: theta-postflop `gpu_wgpu` (feature `gpu-wgpu`, off by default), opt-in only.

**Ante structure**: none; every test spot starts postflop, the pot dead money at the root (100 chips).

## Decision: wgpu (WGSL compute), with CUDA / HIP (`gpu_rt`) kept for later speed

| | (a) `gpu_rt`: CUDA + NVRTC, HIP + hipRTC | (b) wgpu: WGSL on Vulkan / DX12 / Metal |
|---|---|---|
| Vendors | NVIDIA (CUDA), AMD (HIP, ROCm: Linux, a few Windows cards) | NVIDIA, AMD, Intel, any Vulkan or DX12 GPU, one kernel |
| Testable now | **no**: no CUDA or ROCm GPU here or on GitHub's free runners; NVRTC could only check that the source compiles | **yes**: Mesa lavapipe (Vulkan on the CPU) on Linux runners, WARP (DX12 on the CPU) on Windows runners, and this Mac's GPU through wgpu's Metal backend |
| Port from Metal | near 1:1 (C++ templates, `__shared__`, warp intrinsics; but warps are 32 on NVIDIA and 64 on most AMD, where the Metal kernel assumes 32) | a rewrite: no templates or recursion (the per-level walk is generated, one function per level), no 16-bit integers (tables packed into u32), subgroups optional |
| Speed expectation | usually the fastest on NVIDIA | within a small factor of CUDA on the same card for this kind of kernel (unmeasured); bounds-checked by default |
| Workgroup memory | 48 KB (NVIDIA), 64 KB (AMD) | the adapter's limit: WebGPU's default is 16 KB, real adapters 32-64 KB (Apple, WARP, lavapipe 32 KB); the kernel asks for what it needs |
| Dependency | `libloading` only (vendor libraries loaded at run time) | wgpu 31 + naga: about 80 crates in Cargo.lock, behind the off-by-default feature; no SDK to build |

**Chosen: wgpu**, because it is the only option that is correct and *testable now*: every CI push checks the kernel
against the CPU on two operating systems, and the same tests run unchanged on a real GPU later. It covers Intel and
AMD as well as NVIDIA with one source. CUDA stays possible later on the same host-side plan (`subtree_plan`): if the
real-GPU measurement shows wgpu far behind CUDA on NVIDIA, a CUDA dialect kernel over `gpu_rt` reads the same tables.

Dependency policy: theta has no crate allow-list (ARCHITECTURE.md is about layers); the rule followed is the Metal
one: a big or platform-specific dependency only behind an optional feature, off by default. wgpu is built with
`default-features = false` and only `std, wgsl, vulkan, dx12, metal` (no GL, no web); naga only with `wgsl-in`
(the shader validation test). Cargo.lock lists the new crates, but nothing of them is compiled or linked without
`--features gpu-wgpu`.

## What was built

- `crates/theta-postflop/src/subtree_plan.rs`: **the host side, shared by every backend**: which games the kernel
  takes (`prepare`), the pre-order flattening, the cut into units and top nodes (`cut`, `best_cut`: the Metal
  kernel's, moved here unchanged), node table, top table, sweep layouts, terminal coefficients (`terminal_coefs`,
  also used by the Metal kernels), each unit's showdown layout, and the rows in and out of the game
  (`gather_rows`, `scatter_rows`). A support added later (compact 8-bit rows, locks, bunching, ...) adds its tables
  here once; each kernel reads them.
- `crates/theta-postflop/src/gpu_wgpu.wgsl` + `gpu_wgpu.rs`: the walk of the Metal kernel in WGSL and its host.
  Differences from the Metal kernel, all for portability:
  - **No subgroup operations.** The sweep's prefix sums are serial per thread over fixed chunks: the sorted row in
    chunks of `ceil(n / threads)` entries, the chunk totals in groups of 32, each card segment in `threads / 52`
    parts. Subgroup sizes are 4 to 64 across vendors and software adapters; this way the arithmetic depends only on
    the threads per workgroup and the layouts, so the bits are the same across cuts and runs on one adapter. Three
    barriers per terminal with one set of sweep rows, two with two sets (as Metal).
  - **The reach check** (a node no opponent hand reaches is not walked) is a workgroup OR through three atomic flags
    used in rotation, one barrier each, cleared at the start of the kernel (the pipeline does not zero workgroup
    memory: on lavapipe stale flags from an earlier workgroup made 48-unit cuts walk zero-reach nodes; caught by the
    bit-identity test on the first CI run).
  - **Node records and coefficients** are read from device memory (GPU-cached), not copied into workgroup memory:
    WGSL's uniformity rules and FXC treat workgroup reads as varying, and the cache needs the space beside the 32 KB
    adapters' sweep rows. Units are therefore not split by node count.
  - **Workgroup memory** is requested from the adapter: about 26.7 KB at 1326 hands with one set of sweep rows (two
    sets when the adapter has room: NVIDIA, AMD), refused with the reason when the adapter has less.
  - **Copies.** wgpu cannot wrap host memory, so regrets and sums are copied up at the start and down at each
    `sync_strategy_sums` / `finish` (a discrete GPU needs the copy anyway).
  - **Bounds-checked shader**, no `unsafe` in the module: wgpu's default checked path clamps every buffer index. The
    unchecked one (`create_shader_module_trusted`, an `unsafe` call that would need its unsafe-gate entry) is an A/B
    for the real-GPU session.
  - **One program per game shape, not per cut.** The tables' offsets are a header in the table buffer and the walk
    has one function per level of the whole tree, so every cut of a game runs the same compiled program. That makes
    bit identity across cuts hold on every compiler (DXC fuses multiply-adds where it likes, so different programs
    for different cuts gave different bits on WARP at 48 units), and lets the process keep **one device and a cache
    of compiled kernels** (16, by shader text): a second solve of the same shape compiles nothing.
  - Submissions of at most 64 iterations, fewer on big trees (`20000 / terminals`), so no submission runs into a
    driver's watchdog (Windows TDR, 2 s).
- Adapter choice: `THETA_GPU_ADAPTER` (part of the name), `THETA_GPU_FALLBACK=1` (software), else a discrete GPU,
  then integrated, then software; for the same device Vulkan before Metal before DX12. DX12 needs DXC
  (`dxcompiler.dll` on the PATH): FXC rejects the kernel ("thread sync operation found in varying flow control",
  first CI run), and the error says so.
- Same supported set as the Metal subtree kernel: chip EV with rake, utility tables (ICM, bounties), DCFR with sums
  (f32), DCFR+ last iterate without sums (low_memory), chance nodes (turns, flops). Refused with the reason:
  compact and 16-bit storage, shared river subtrees, bunching, locks, other CFR variants, more than 1326 hands.

## Correctness (the safety layer)

The safe variant is the CPU kernel (fast.rs); the tests are the Metal kernel's, against it:

| test | what |
|---|---|
| `wgpu_matches_the_cpu_kernel` | DCFR with rake, 60 iterations: Ks7d2c5h9s (50 %) and QhJd4c4s9h (33 / 75 / 150 %, cap 3), cut into 1, 4 and 48 units; a 1081-hand river (two hands per thread); a turn (chance nodes in units and the top tree), 1, 6, 48 units. Rivers: every average-strategy entry within 0.01, exploitability and EVs within 0.2 % pot; turn: reach-weighted mean gap under 6e-3 |
| `wgpu_is_bit_identical_across_cuts_and_runs` | race detector: rivers, the 1081-hand river and the turn, 1 / 4 / 48 units, each twice: the same bits |
| `wgpu_matches_the_cpu_kernel_under_icm` | ICM 50/30/20, 300 iterations, river and turn, sums read between chunks: gains, values and root hand EVs within the Metal kernels' bars |
| `wgpu_low_memory_matches_the_cpu_kernel` | DCFR+ last iterate, no sums, 200 iterations, river and turn: regrets >= 0 and finite, exploitability and EVs within the bars |
| `wgpu_refuses_unsupported_games` | the reason, no adapter needed |
| `wgpu_shader_validates` | the generated WGSL parses and validates in naga for a river, a turn, both modes and three thread counts: runs on any machine, GPU or not |
| `subtree_plan::cut_partitions_the_tree` | the cut: every node a top node or under exactly one unit root, units within the node cap |

`THETA_GPU_TEST=1` makes a missing adapter fail the tests instead of skipping them (CI sets it).

### Results

Linux, Mesa lavapipe 25.2.8 (LLVM 20, Vulkan on the CPU; CI run 50547418551, ubuntu-24.04), and this Mac's GPU through
wgpu's Metal backend (M3 Pro), against the CPU kernel after the same iterations:

| spot | lavapipe | M3 Pro (wgpu Metal, fast math) |
|---|---|---|
| Ks7d2c5h9s river, 1 / 4 / 48 units (13 units at most) | exploitability 0.223199 vs CPU 0.223199, largest strategy gap 2.2e-5, mean 5.9e-7; the same bits for every cut | 0.223200, largest 5.3e-6 |
| QhJd4c4s9h river (3 sizes, cap 3), 1 / 4 / 48 units | 0.232176 vs 0.232339, largest 3.5e-4, mean 2.8e-5 | 0.232274, largest 1.4e-4 |
| wide river (1081 hands both, two per thread) | 0.194557 vs 0.194558, largest 6.2e-5 | 0.194558, largest 3.8e-5 |
| Ks7d2c5h turn, 1 / 6 / 48 units | 0.311504 vs 0.307396, OOP EV 52.86957 vs 52.86964, reach-weighted mean gap 2.37e-3 (Metal subtree kernel 1.25e-3, breadth-first 5.77e-3; the single largest entry 0.35, the exact-tie entries both Metal paths also have) | mean gap 4.07e-3 |
| ICM river / turn, 300 iterations | gains within 3e-4, values within 2e-3 | same bars pass |
| low_memory river / turn, 200 iterations | exploitability 0.21862 vs 0.21859; turn 0.15907 vs 0.14520 (within the bar 0.25 x + 0.02) | river 0.21858; **turn 0.493 vs 0.145**: drifts |
| bit identity (3 spots x 3 cuts x 2 runs) | identical | identical |

**Fast math on wgpu's Metal backend.** wgpu creates Metal libraries with Apple's default options, fast math on
(approximate division and reassociation); the native Metal kernels set it off. A turn's last iterate (DCFR+ without
sums) amplifies the difference: after 200 iterations 0.493 vs the CPU's 0.145, while lavapipe (no fast math) gives
0.159 with the same shader. macOS's `device: "gpu"` uses the native Metal kernel, so the low_memory turn bar is
not checked on wgpu's Metal backend (the test prints why); Vulkan and DX12 are held to it.

**First-run findings** (fixed): stale workgroup memory on lavapipe (the reach flags were not cleared; the bit-identity
test failed at 48 units), FXC on WARP (rejects barriers in what it calls varying flow control; DXC is needed),
workgroup sizes counted in 16-byte steps by wgpu, and naga's MSL output for a `Row` assigned into an array of
`array<f32, HPT>` (declared `array<Row, AMAX>` instead).

## CI

`.github/workflows/gpu.yml` (job `gpu`, called from ci.yml, so every merge train's `ci/**` run and every push to main
runs it; a push to `gpu/**` runs only it: `scripts/ci-branch.sh REF --prefix gpu`): build the feature and run the
kernel's tests on `ubuntu-24.04` with Mesa lavapipe (`mesa-vulkan-drivers`, `WGPU_BACKEND=vulkan`) and on
`windows-2025` with WARP (`WGPU_BACKEND=dx12`, DXC v1.8.2502 downloaded onto the PATH). WARP compiles a deep tree's
kernel for many minutes (the QhJd4c4s9h river with three sizes and cap 3 and the turn did not finish in 45 minutes),
so the Windows job runs the smallest river's tests only (`THETA_GPU_TEST_SPOTS=small`: CPU agreement at 1 / 4 / 48
units, bit identity, ICM, low_memory); Linux runs them all, plus an end-to-end `theta --json call postflop_solve`
with `device: "gpu"` against `device: "cpu"` (run 50550582437: exploitability 0.08482 vs 0.08491 % pot, OOP game
value 43.36433 vs 43.36435, `run.gpu_kernel` "wgpu" on llvmpipe).

Passing run 50553366963 (gpu/xplat5): Linux 5 min (build 70 s, the kernel's tests 44 s, the theta build and the
end-to-end solve 2 min), Windows 16 min (build 2.5 min, tests 13.5 min: WARP compiles each of the two kernels, DCFR and
low_memory, in about 6 minutes; the pipeline cache reuses them for the other tests). About 21 runner-minutes per run;
five iteration runs in all (gpu/xplat1-5, about 90 runner-minutes, free on the public repository).

## Not measured: speed

Nothing here is a speed claim: lavapipe and WARP run on the CPU, and wgpu's Metal backend is not the Mac's GPU path
(the native Metal kernel is). `device: "auto"` never picks this kernel without a measurement: theta tune's device
classes decide per machine.

**The plan for the real-GPU measurement** (ROADMAP, cross-platform item 3; within the $15 budget, cost shown
before the run, auto-terminating; not done). 2026-12-19: it runs on a rented Runpod GPU instead of AWS,
automated by `scripts/gpu-cloud/` (bench_gpu.sh in the pod, runpod.sh on the Mac; scripts/gpu-cloud/README.md), with
the timings from the new `wgpu_bench` example; the steps below stay the plan:
1. One AWS `g6.xlarge` (NVIDIA L4, 4 vCPU, 16 GB; about $0.80/h on demand, Ubuntu 24.04 Deep Learning Base AMI with the
   NVIDIA driver and Vulkan ICD), an hour at most; a second short run on an AMD instance (`g4ad.xlarge`, Radeon Pro
   V520, about $0.38/h) if budget allows. The instance shuts itself down after 90 minutes (`shutdown -h +90`).
2. Build there: `cargo build --release -p theta-postflop --features gpu-wgpu --example gpu_bench` (the bench gains a
   `--wgpu` mode in the same change as the routing) and the theta binaries with `--features gpu-wgpu`.
3. Correctness first: `THETA_GPU_TEST=1 cargo test --release -p theta-postflop --features gpu-wgpu --lib gpu_wgpu`.
4. Speed: CPU (all vCPUs; note the instance's 4 vCPU is a weak CPU baseline, so also log the per-thread ratio) vs the
   wgpu kernel on river_polar, river_srp, river_big, river_wide and turn (chip EV, ICM, low_memory), medians of 3,
   with the A/B of the unchecked shader (`create_shader_module_trusted`) and of the second set of sweep rows.
5. `theta tune` on that machine: whether `auto` would pick the GPU for any class; the results README records
   the machine, driver, numbers and the per-class choice, and whether a CUDA kernel over `gpu_rt` is worth writing.

## Files

- `crates/theta-postflop/src/subtree_plan.rs`, `gpu_wgpu.rs`, `gpu_wgpu.wgsl`; `Cargo.toml` (feature `gpu-wgpu`).
- `.github/workflows/gpu.yml`, `ci.yml` (calls it), `scripts/ci-branch.sh` (`--prefix gpu`).
