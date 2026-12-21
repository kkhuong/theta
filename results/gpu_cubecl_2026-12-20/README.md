# CubeCL as Theta's one GPU kernel source? (2026-12-20)

Kevin's rule, set beforehand: if CubeCL (github.com/tracel-ai/cubecl, the Burn project's Rust GPU language) matches
the hand-written kernels (speed within ~5 %, the same answers) on Metal and on NVIDIA, Theta adopts it as the one
kernel source. If it doesn't, Theta keeps the hand-written kernels (Metal + WGSL, maybe CUDA later).

## Decision (Kevin, 2026-12-20): native Metal on the Mac, CubeCL everywhere else

The verdict below was the evaluation's. Kevin's decision after it: **native Metal kernels stay on the Mac; CubeCL becomes
the GPU kernel for everything else** (NVIDIA through CUDA or Vulkan, AMD, Intel), replacing the hand-written WGSL kernel.

Migration, phase 1 (Mac only, no cloud):
1. **Router** (branch theta-cubecl-router): `gpu_kernel` routes `device: "gpu"` to CubeCL off macOS (CUDA when built and
   its driver starts, else CubeCL's wgpu runtime on Vulkan / DX12); `THETA_GPU_KERNEL=metal|cubecl|wgsl`,
   `THETA_CUBECL_RUNTIME=cuda|wgpu|metal`; `theta tune`'s fingerprint names the kernel and runtime; every refusal loud.
   CI job `gpu cubecl` on lavapipe and WARP.
2. **Node and layout caching** (branch theta-cubecl-cache): the native Metal kernel's remaining design ported (below,
   "Phase 1 Mac numbers").
3. **Parity plan** with estimates, ordered: docs/PLATFORMS.md, "GPU kernels off the Mac: CubeCL": caching, bounds checks
   per backend, suit isomorphism, compact 8-bit rows, flops, exact bunching, batch mode, both mode, then host-paged turn
   groups for trees larger than a discrete card's memory (GTOpen PR #255's design, Apache-2.0; added by Kevin
   2026-12-20; irrelevant on Apple unified memory), then removing the WGSL kernel.
4. **Bounds checks per backend**: CUDA and native Metal checked (cheap there); WGSL backends unchecked behind Theta's
   unsafe gate, the SAFETY argument the plan checker `shader_bounds` (shared with the WGSL kernel once
   theta-wgpu-unchecked merges), the checked path kept in the tests.

NVIDIA confirmation runs (Runpod, a separate brief with a dollar cap) come after phase 1.

### Phase 1 status (2026-12-20)

- **Router** (theta-cubecl-router, merging with theta-cubecl-cache). CI's `gpu cubecl` job passed on lavapipe (Vulkan) and WARP (DX12):
  `postflop_solve` with `device: "gpu"` reports `run.gpu_kernel: "cubecl"` ("CubeCL wgpu: llvmpipe ...") and agrees with
  the CPU (exploitability 0.0848 vs 0.0849 % of the pot, OOP EV 43.3643 vs 43.3643). setup.yml: `scripts/setup.sh`
  builds `gpu-cubecl` and its verification solve ran on the CubeCL kernel. On the Mac, `THETA_GPU_KERNEL=cubecl` runs
  the same route on CubeCL's Metal runtime (exploitability 0.08485 vs native Metal 0.08486 vs CPU 0.08491 %).
- **Caching** (theta-cubecl-cache, opt-in `THETA_CUBECL_CACHE=1`): node records and terminal coefficients in workgroup
  memory (units cut under NCAP, as the native kernel), the fold and unit showdown layouts in registers, the top walk's
  unit rows prefetched into the sweep rows, `levels` = the native kernel's DREL. **Bits**: with the plane sweep,
  identical to the native Metal kernel on river (8,576 entries), wide river (43,240), turn (491,188) and low_memory
  river (4,288) (`gpu_cubecl_metal_cache_keeps_the_bits`); with and without the cache identical on Metal, wgpu on Metal
  and lavapipe, also at smaller devices' workgroup memory (24, 20, 16 and 12 KB: units that fit beside units that do
  not, one set of sweep rows) and with workgroup memory filled with garbage first (the kernel reads nothing it did not
  write).
- **WARP refuses the cache.** In the merge's CI (run 50678980457) the cached kernel on WARP (Windows' software D3D12
  adapter, planes of 4) gave wrong values on the turn: 467,889 of 491,188 words different, exploitability 51.46 for
  4.89, the same wrong bits on every repeat, at every workgroup size but the smallest (where the cache takes one set of
  sweep rows). Run first in a fresh process the same cached turn was right, and one diagnostic variant (coefficients
  read from device memory) hung for 25 minutes. Nothing reproduces it on the Mac or lavapipe, poisoned workgroup memory
  included, so it is WARP's own; `with_variant` turns the cache off on WARP and the test checks that. A real D3D12 GPU
  is still unverified (the cache is opt-in, and wgpu takes Vulkan first on most Windows GPUs).
- **Mac timing: deferred.** The A/B (`run_cache.sh`, under `scripts/bench.sh lock --quiet`) started at 11:05 on a
  machine at load 41-63 (other agents, and Kevin playing online poker on the Mac), so it was stopped after 21 runs
  (`raw/mac_cache_noisy_partial.jsonl`: river only; every CubeCL path 2-3x its quiet time; useless for speed, it only
  confirms the bits). It runs again with load < 3 (the night window); until then the cache stays opt-in, per Kevin's
  rule that GPU changes are on by default only when measured better. Quiet baseline to beat (plane, no cache,
  unchecked, 06:08 run above): river 1.02-1.03x, river_big 1.24-1.28x, river_wide 1.28-1.45x, turn 1.21-1.31x native.

## Verdict of the evaluation: DON'T (not yet). Keep the hand-written Metal + WGSL kernels.

The answers are no problem: CubeCL gives the same answers, often bit for bit. NVIDIA is no problem either: CubeCL
is ahead there. Apple misses the bar. With the same algorithm, giving the same bits, CubeCL's Metal kernel is
**1.21-1.45x slower** than Theta's native Metal subtree kernel on 6 of 10 cases (river_big, river_wide, turn); the bar
was 1.05. It is within the bar on river (1.02-1.03x) and faster on river_polar.

- **Mac M3 Pro.** The fair comparison is the CubeCL port that copies the native Metal kernel's simdgroup prefix sums
  (`THETA_CUBECL_PLANE=1`). It is **bit-identical to the native Metal kernel in all 10 cases** (5 spots × f32 / li).
  Its speed against native Metal:
  - river 1.02-1.03x;
  - river_big 1.24-1.28x;
  - river_wide 1.28-1.45x;
  - turn 1.21-1.31x;
  - river_polar 0.64-0.66x (CubeCL is faster here).

  CubeCL is faster than the hand-written WGSL kernel on this Mac (0.6-0.8x of its time).
- **NVIDIA RTX 4090.** The CubeCL kernel on CubeCL's CUDA runtime runs at **0.50-1.02x the time** of the hand-written
  WGSL kernel on Vulkan. That is up to 2x faster: turn 0.51x, river_big 0.52-0.56x, river 0.64-0.65x, river_wide and
  river_polar about 1.0x. That run used CubeCL's checked launch and the WGSL-style sweep.

  CubeCL on Vulkan:
  - with bounds checks: 1.04-3.9x slower than the hand-written WGSL;
  - without them (`THETA_CUBECL_UNCHECKED=1`): 0.60-0.98x of its time over two hosts, except river_polar at
    1.4-1.6x.

  Unchecked CubeCL against unchecked hand-written WGSL has not been measured on NVIDIA.
- **Accuracy.** Every CubeCL path passes the CPU kernel's bars of the wgpu kernel's tests: rivers strict, turns
  within the mean-gap bar, low_memory, the race detector over cuts and repeats. Three bit-for-bit matches:
  - the plane variant on Metal = the native Metal kernel, all 10 cases;
  - CubeCL WGSL on NVIDIA Vulkan = the hand-written WGSL kernel (every case where the hand-written one is correct);
  - CubeCL CUDA = CubeCL native Metal, every case. One kernel source gave identical bits on two vendors' GPUs.
- **A bug found in the hand-written WGSL kernel (not in CubeCL).** On the secure RTX 4090 pod (driver 595.112.07),
  `gpu_wgpu` returns a **wrong answer on river_polar**: exploitability 78.57 % of the pot against 0.0046 % on the
  CPU. It is wrong for f32 and li, deterministically, in every repeat. Driver 580.173.02 (pods 1 and 2) is correct,
  and so is the CubeCL WGSL port on driver 595. My guess (not confirmed): undefined behaviour in the hand-written
  kernel, probably workgroup memory it reads before writing (the pipeline skips zero-initialisation). That is
  slot b's file, so it is reported, not fixed here. It reproduced on a second driver-595 host (pod 4).

What it would take to reach ADOPT:
1. Port the rest of the native Metal kernel's design into the CubeCL kernel: node records and layouts cached in
   registers and threadgroup memory. The prefix sums alone closed half of the gap.
2. Re-measure on Metal. The bar is within 5 % of `gpu_subtree` on every spot.
3. CubeCL's checked mode costs 1.5-8x on WGSL backends. Either upstream makes it cheaper, or Theta runs unchecked
   (Theta's own `unsafe` gate, with the differential tests as the safety net).
4. Upstream CubeCL has to settle: it is alpha, the 0.11 API changed, a patch release of llvm-sys broke the CUDA
   build, and two Metal correctness issues are open.

The case for CubeCL is CUDA, not Metal. If Theta wants a CUDA kernel later (Kevin's "maybe CUDA later"), this
prototype is already the fastest NVIDIA path measured: write the CUDA kernel in CubeCL, not hand-written CUDA C++.

**Ante structure:** none. Every spot is postflop with no ante, and the dead money is in the pot (1000 chips;
river_polar 100).

## Facts (checked against CubeCL's repository at v0.11.4, crates.io and GitHub on 2026-12-20)

| | |
|---|---|
| Version | 0.11.4 stable (2026-11-09); 0.12.0-pre.3 (2026-11-30). Minor releases every 2-3 months, pre-releases monthly |
| Status | README: "currently in alpha ... expect breaking changes between minor versions. We recommend pinning". Pinned here: `=0.11.4` |
| Licence | MIT OR Apache-2.0 (compatible with Theta's AGPL-3.0-or-later) |
| Activity | 2,568 stars, 329 forks, 100+ commits in the last month, 100+ contributors, 288 open issues (37 open mention Metal) |
| Users | Burn (16.5k stars: burn-cubecl, burn-wgpu, burn-cuda, burn-rocm); 158 reverse dependencies on crates.io |
| Backends | **CUDA**: LLVM NVPTX (bundled LLVM, PTX loaded by the driver), or CUDA C++ through NVRTC (`cuda-cpp`). **ROCm/HIP**: LLVM AMDGPU, or HIP C++. **wgpu**: WGSL through naga (Vulkan, Metal, DX12, WebGPU), SPIR-V passthrough on Vulkan (`wgpu-spirv`), MSL passthrough on Metal (`wgpu-msl`). **Native Metal runtime** (`cubecl-metal`, objc2-metal, new in 0.11). **CPU** (LLVM/MLIR) |
| Workgroup memory | yes (`Shared<[T]>::new_slice`, comptime size) |
| Plane (subgroup) ops | yes (`plane_sum`, `plane_exclusive_sum`, `plane_shuffle`, ...), feature-flagged per device. Metal and NVIDIA: plane 32 |
| Atomics | yes, u32 in workgroup memory (`fetch_or`, `load`, `store`) |
| f32 math control | Native Metal: `MTLMathMode::Safe` + precise functions; fast math only per operation, opted in. wgpu backends: whatever wgpu does (fast math on wgpu's Metal backend, the same as Theta's WGSL kernel) |
| Many small dispatches | Each `launch` is queued on CubeCL's stream and batched into command buffers. Measured, river_polar (5000 iterations, 4 launches each): native Metal runtime 0.035 ms/iteration vs native subtree 0.118 and hand-written WGSL 0.054; CUDA 0.031 vs WGSL-Vulkan 0.032 |
| Host ↔ device | `client.create_from_slice` and `read_one` copy. The Metal runtime's buffers are shared-storage, but there is **no API to wrap existing host memory**, so unlike `gpu_subtree` the game's rows are copied. Sync of the sums: 0.07-0.08 ms on Metal (native kernel 0.0003 ms), 0.15 ms on NVIDIA |
| Kernel compile (JIT, first launch) | Mac: 0.3-0.6 s. RTX 4090: 0.8-4.8 s (CUDA, LLVM) |
| Build time | Cold, pod with 64 vCPU (EPYC 7532), `gpu-wgpu,gpu-cubecl,gpu-cubecl-cuda`: 285 s for the bench + 229 s for the tests, including the bundled LLVM download. For comparison, the hand-written wgpu kernel: 80 s on a 20-vCPU pod |
| Binary size | Mac: cubecl_bench (CubeCL wgpu + MSL + native Metal, plus Theta's own Metal and wgpu) **42.0 MB** vs **5.7 MB** for `wgpu_vs_metal` (Theta's Metal + wgpu only). Linux with CUDA (static LLVM): **91.9 MB** |
| Dependencies | About 4,200 lines more in Cargo.lock. A second wgpu (30, next to Theta's 31). LLVM via `tracel-llvm-bundler` for CUDA |

## The prototype

- `crates/theta-postflop/src/gpu_cubecl.rs` (feature `gpu-cubecl`, off by default; `-msl`, `-spirv`, `-metal` and
  `-cuda` sub-features choose runtimes).
  - It re-implements the hand-written WGSL kernel (`gpu_wgpu.wgsl`, itself from the Metal `gpu_subtree.rs`) as
    `#[cube]` Rust, over the same `subtree_plan` host plan and table layout.
  - It covers the whole subtree walk: the terminal sweep with per-card prefix sums, regret matching, reach
    propagation, chance nodes and the top tree. It is more than the sweep the task asked for, so whole solves can be
    timed and checked against both hand-written kernels.
  - WGSL's per-level `visit_D` functions are one Rust function recursing on a comptime depth, which CubeCL inlines.
  - `THETA_CUBECL_PLANE=1` swaps in the native Metal kernel's sweep: one chunk per simdgroup, plane prefix sums,
    shuffles for the chunk offsets.
  - `THETA_CUBECL_UNCHECKED=1` uses `launch_unchecked`.
  - `wgpu_client_minimal` creates the wgpu device itself (no optional features): see "Risks".
  - Not wired into the solver; `gpu_kernel` never picks it.
- `examples/cubecl_bench.rs` times one path per process. Paths:
  - `cpu`;
  - `metal_sub` (native Metal);
  - `wgpu` (hand-written WGSL);
  - `cc_wgsl`, `cc_auto`, `cc_min` (CubeCL's wgpu runtime);
  - `cc_metal` (CubeCL's native Metal runtime);
  - `cc_cuda`.

  Each run prints the answers and an FNV fingerprint of every regret and strategy sum.
- Tests: `gpu_cubecl_{wgsl,auto,metal,cuda}_matches_the_cpu_kernel`, with the CPU bars of `gpu_wgpu`'s tests.
  Results:
  - on the Mac, all three Metal paths passed;
  - on the RTX 4090, the CUDA test passed;
  - the tests also print how many entries are bit-identical to the hand-written WGSL kernel.
- The unsafe gate: `CubeclSolver::iterate` (`BufferArg::from_raw_parts`, `launch_unchecked`) is listed in
  `safety/unsafe_sites.toml`.

## Settings

- **Spots** (wgpu_vs_metal's games):
  - river = river_srp Kh7d2c5s9h: BB defend vs BTN open, stack 2000, bets 33 / 75 % + all-in, cap 2;
  - river_polar: KcQd7h4s2c, KK,65s vs QQ, pot 100;
  - river_big: 6 bet sizes, 2 raise sizes, cap 3;
  - river_wide: 1081 × 1081;
  - turn: Kh7d2c5s.

  Payoff: chip EV. Storage: f32 (DCFR with sums) or li (low_memory: DCFR+ last iterate). Iterations: river_polar
  5000, river 1000, river_big and river_wide 300, turn 100.
- **Protocol.** Each run is a fresh process. The first iteration (the JIT compile) is timed separately and left out
  of ms per iteration. 3 repeats with the GPU paths rotated each repeat, medians reported.
- **Mac.** M3 Pro, 11 cores, 14-core GPU, macOS 26.5.1. Three runs, each under `scripts/bench.sh lock --quiet`
  (1-minute load under 3):
  - `run.sh`: every path, 05:29-05:31;
  - `run_unchecked.sh`;
  - `run_plane.sh`: 06:08-06:10.

  Build: `cargo build --release -p theta-postflop --features gpu,gpu-wgpu,gpu-cubecl,gpu-cubecl-msl,gpu-cubecl-metal
  --example cubecl_bench`.
- **RTX 4090 (Runpod)**, `scripts/gpu-cloud/bench_cubecl.sh` (run then through an env variable; on main now
  `runpod.sh run --script scripts/gpu-cloud/bench_cubecl.sh`):
  - **pods 1 and 2**: community, Xeon 8352V, driver 580.173.02. **CUDA did not work on either host** (`cuInit`
    returned 999 even from a plain C program), so only Vulkan was measured there;
  - **pod 3**: secure, image `nvidia/cuda:12.8.1-base-ubuntu24.04`, EPYC 7532, driver 595.112.07. CUDA worked:
    every path, the CUDA test;
  - **pod 4**: secure, EPYC 75F3, driver 595.112.07, the A/B of CubeCL's variants (`THETA_BENCH_SKIP_MAIN=1`).
- **Files.**
  - `summary.md`: every table, made by `snake summarize.py > summary.md`;
  - `raw/mac_*.jsonl`: Mac runs;
  - `raw/rtx4090_pod1_*.jsonl`: pod 1;
  - `raw/pod2/`, `raw/pod3/`, `raw/pod4/`: each pod's results folder and log.

## Mac M3 Pro (ms per iteration, medians of 3)

The CubeCL port in WGSL style (no subgroup operations; the first run, checked launch):

| case | CPU | native Metal subtree | hand-written WGSL | CubeCL native Metal | CubeCL wgpu (MSL) | **CubeCL Metal / native** | hand-written WGSL / native |
|---|---|---|---|---|---|---|---|
| river f32 | 0.0618 | 0.0737 | 0.1367 | 0.0976 | 0.0953 | **1.32** | 1.86 |
| river li | 0.0652 | 0.0613 | 0.1303 | 0.0928 | 0.0932 | **1.51** | 2.13 |
| river_big f32 | 0.2671 | 0.1522 | 0.3456 | 0.2501 | 0.2376 | **1.64** | 2.27 |
| river_big li | 0.2981 | 0.1444 | 0.2889 | 0.2323 | 0.2537 | **1.61** | 2.00 |
| river_wide f32 | 0.2022 | 0.1169 | 0.2741 | 0.1834 | 0.1752 | **1.57** | 2.35 |
| river_wide li | 0.2178 | 0.1103 | 0.2346 | 0.1830 | 0.1749 | **1.66** | 2.13 |
| river_polar f32 | 0.0012 | 0.1283 | 0.0558 | 0.0369 | 0.0446 | **0.29** | 0.43 |
| river_polar li | 0.0018 | 0.1378 | 0.0543 | 0.0348 | 0.0432 | **0.25** | 0.39 |
| turn f32 | 2.0657 | 2.9645 | 7.6647 | 5.1324 | 5.2637 | **1.73** | 2.59 |
| turn li | 2.2168 | 2.6073 | 7.3126 | 4.9088 | 4.8590 | **1.88** | 2.80 |

The unchecked launch changes nothing on Metal (`summary.md`): MSL's checked mode is cheap.

With the native Metal kernel's plane prefix sums (`THETA_CUBECL_PLANE=1`; `run_plane.sh`):

| case | native Metal subtree | CubeCL Metal, WGSL-style | CubeCL Metal, plane | CubeCL Metal, plane, unchecked | **plane unchecked / native** | bits vs native |
|---|---|---|---|---|---|---|
| river f32 | 0.0721 | 0.0905 | 0.0750 | 0.0742 | **1.03** | identical |
| river li | 0.0691 | 0.0897 | 0.0744 | 0.0707 | **1.02** | identical |
| river_big f32 | 0.1555 | 0.2316 | 0.1849 | 0.1996 | **1.28** | identical |
| river_big li | 0.1325 | 0.2254 | 0.1835 | 0.1638 | **1.24** | identical |
| river_wide f32 | 0.1030 | 0.1857 | 0.1581 | 0.1499 | **1.45** | identical |
| river_wide li | 0.0987 | 0.1877 | 0.1326 | 0.1266 | **1.28** | identical |
| river_polar f32 | 0.1180 | 0.0350 | 0.0778 | 0.0775 | **0.66** | identical |
| river_polar li | 0.1239 | 0.0347 | 0.0782 | 0.0791 | **0.64** | identical |
| turn f32 | 2.9595 | 5.1235 | 3.6617 | 3.5861 | **1.21** | identical |
| turn li | 2.5969 | 4.9097 | 3.4015 | 3.4060 | **1.31** | identical |

Why the gap remains: `gpu_subtree` also keeps each unit's node records, coefficients and sweep layouts in registers and
threadgroup memory. The CubeCL port, like the WGSL kernel, reads them from device memory. That is the next step if
this is revisited (point 1 above).

## RTX 4090 (ms per iteration, medians of 3)

Pod 3 (secure, driver 595.112.07; CubeCL launches checked, WGSL-style sweep):

| case | CPU (64 vCPU) | hand-written WGSL (Vulkan) | CubeCL WGSL (Vulkan, `cc_min`) | CubeCL CUDA | **CUDA / WGSL** | CubeCL WGSL / WGSL |
|---|---|---|---|---|---|---|
| river f32 | 0.0897 | 0.1009 | 0.1047 | 0.0659 | **0.65** | 1.04 |
| river li | 0.0965 | 0.0894 | 0.0942 | 0.0572 | **0.64** | 1.05 |
| river_big f32 | 0.3963 | 0.2655 | 0.3423 | 0.1477 | **0.56** | 1.29 |
| river_big li | 0.4412 | 0.2782 | 0.3355 | 0.1458 | **0.52** | 1.21 |
| river_wide f32 | 0.2535 | 0.1523 | 0.4317 | 0.1552 | **1.02** | 2.83 |
| river_wide li | 0.2714 | 0.1436 | 0.4300 | 0.1427 | **0.99** | 2.99 |
| river_polar f32 | 0.0030 | 0.0318 (**wrong answer**) | 0.0624 | 0.0313 | **0.98** | 1.96 |
| river_polar li | 0.0044 | 0.0313 (**wrong answer**) | 0.0632 | 0.0316 | **1.01** | 2.02 |
| turn f32 | 2.8205 | 1.7318 | 6.7503 | 0.8857 | **0.51** | 3.90 |
| turn li | 2.9290 | 1.6994 | 6.3240 | 0.8465 | **0.50** | 3.72 |

The cost of CubeCL's checked launch on Vulkan (pod 1, f32):

| spot | hand-written WGSL | CubeCL checked | CubeCL unchecked | **unchecked / hand-written** |
|---|---|---|---|---|
| river | 0.0715 | 0.1059 | 0.0699 | **0.98** |
| river_big | 0.2047 | 0.3583 | 0.1888 | **0.92** |
| river_wide | 0.1275 | 0.4237 | 0.1209 | **0.95** |
| river_polar | 0.0303 | 0.0428 | 0.0429 | **1.41** |
| turn | 1.3625 | 9.0429 | 1.1408 | **0.84** |

Pods 1 and 2 (driver 580) gave the same picture as each other: CubeCL WGSL checked at 1.5-6.9x the hand-written
kernel (`summary.md`).

Pod 4 (secure, driver 595), CubeCL's variants against the hand-written WGSL kernel, f32 (p = plane-op sweep,
u = unchecked launch):

| spot | hand-written WGSL | CubeCL WGSL u | CubeCL CUDA u | CubeCL CUDA p | CubeCL CUDA p+u | **best CubeCL / WGSL** |
|---|---|---|---|---|---|---|
| river | 0.1001 | 0.0751 | 0.0621 | 0.0621 | 0.0656 | **0.62** |
| river_big | 0.2865 | 0.1726 | 0.1593 | 0.1462 | 0.1576 | **0.51** |
| river_wide | 0.1530 | 0.1018 | 0.1564 | 0.1222 | 0.1218 | **0.67** |
| river_polar | 0.0314 (**wrong answer**) | 0.0500 | 0.0237 | 0.0651 | 0.0672 | **0.75** |
| turn | 1.6456 | 1.0778 | 0.8200 | 0.8210 | 0.8826 | **0.50** |

On NVIDIA the plane sweep helps river_big and river_wide, but on river_polar it is 2x slower: plane loops over
tiny ranges. Theta's router would pick per spot.

## Accuracy

- **Against the CPU kernel.** Every path's exploitability and EVs match the CPU kernel after the same iterations
  (`summary.md`, "answers"; tests in `raw/pod3/.../tests_summary.txt`). The CPU bars of `gpu_wgpu`'s tests:
  - rivers: largest strategy gap 1.0e-5 to 9.8e-4 (bar 1e-2);
  - turn: mean gap 2.6e-3 on native Metal and CUDA (safe math). On the wgpu MSL path it is 5.5e-3, which is fast
    math, near the 6e-3 bar.
- **Bits.**
  - CubeCL Metal with the plane sweep = native Metal, 10 of 10 cases.
  - CubeCL WGSL = hand-written WGSL on NVIDIA Vulkan (pod 3), 8 of 8 cases where the hand-written one is correct.
  - CubeCL CUDA = CubeCL native Metal (WGSL-style), 10 of 10.
  - Cuts and repeats are bit-identical on every CubeCL runtime (the race-detector test).
- **The hand-written WGSL kernel on driver 595**: river_polar wrong (above). Driver 580 is correct. For slot b.

## Risks

- **Maturity and churn.**
  - Alpha, with breaking API changes between minors. In 0.11 launches lost their runtime type parameter, and the
    `Runtime` trait is outside the prelude (the prototype reaches it through `cubecl::__private`).
  - llvm-sys 231.0.6, a patch release, broke the CUDA build: it gates functions behind `disable-alltargets-init`,
    which pliron-llvm needs. The lock pins 231.0.0, CubeCL's own lock version.
- **Device setup.**
  - CubeCL's wgpu device request asks for *every* feature the adapter lists, plus the experimental ones. On
    Runpod's partly mounted NVIDIA driver that fails ("Initialization of an object has failed"), while Theta's
    minimal request works. Workaround: `wgpu_client_minimal`.
  - The SPIR-V path builds its own Vulkan device through ash and fails the same way.
- **Upstream correctness on Metal.** Two open issues:
  - #2540: wrong reductions on an M1 Pro;
  - #2200: generated MSL differs between processes, so Apple's shader cache never hits.

  Neither showed up here: answers matched, and the 0.3-0.6 s JIT happens every process.
- **Debugging.** Errors come from the `#[cube]` macro's expansion (borrow and From errors on generated types). The
  generated MSL, WGSL or PTX is not visible without extra tooling. A kernel bug is one level further from the source
  than with hand-written MSL or WGSL.
- **Size and build.** About 4,200 lock lines, a second wgpu, bundled LLVM for CUDA, +36 MB on the Mac binary, a
  92 MB Linux binary with CUDA, and minutes of extra cold build.
- **No zero-copy.** Theta's rule "share memory between CPU and GPU" is not reachable through CubeCL's API (no
  host-memory import).
- **Checked mode** is the safety layer CubeCL offers. On WGSL backends it costs 1.5-8x, so a production path would
  use unchecked launches behind Theta's own unsafe gate.

## Migration plan, if this is revisited and passes

1. **What moves first.** A CUDA path (`device: "gpu"` on NVIDIA with a CUDA driver) on CubeCL-CUDA. Today it is the
   fastest NVIDIA path, and Theta has no CUDA kernel to lose. Behind a feature, routed by `gpu_kernel` only where
   `theta tune` measured it faster.
2. Port the native Metal kernel's caching into the CubeCL kernel. Then replace `gpu_wgpu.wgsl` with CubeCL's wgpu
   runtime (unchecked, with a minimal device) once it is within 5 % of the hand-written WGSL on Vulkan, DX12 and
   lavapipe CI.
3. Replace `gpu_subtree.rs` only when the CubeCL Metal kernel is within 5 % on every spot, including compact and
   16-bit storage and bunching (not ported yet).
4. **What is deleted after.** `gpu_wgpu.wgsl` and its host, then `gpu_subtree.rs`'s MSL. `subtree_plan` stays as the
   shared host plan.

## Cost

Runpod, RTX 4090:

| pod | cloud | minutes | cost | what it was |
|---|---|---|---|---|
| 1 | community | 63 | $0.36 (estimate) | dev pod; the billing read gave $0.034, an incomplete hour |
| 2 | community | 15 | $0.085 | |
| 3 | secure | 13 | $0.19 | |
| 4 | secure | 11 | $0.16 | |

Total for this task: about **$0.80** (estimates: rate × minutes). Every pod was terminated (`runpod.sh status`: none
left). Ledger: `results/gpu_cloud/ledger.tsv`.

The prototype's tooling also changed `scripts/gpu-cloud/runpod.sh`:
- `THETA_BENCH_DEV` and `THETA_BENCH_SKIP_MAIN` are passed through;
- results folders named `gpu_cubecl_cloud_` are accepted;
- the launch bug (`launch` dying silently with no live pod) and a `--script` option were also fixed on main in
  parallel; main's versions were kept at the merge.

## Mac: the kernel cache and plane reductions, quiet machine (2026-12-20 22:08)

`run_cache.sh` on the M3 Pro with the leaf-net workers paused and the bench lock held (raw/mac_cache.jsonl, the
machine in raw/mac_cache.jsonl.machine; the earlier noisy partial run is raw/mac_cache_noisy_partial.jsonl). Native
Metal here is the Metal subtree kernel (`metal_sub`); ms per iteration, medians of 3. No ante: the spots start
postflop, pot 1000 chips (river_polar 100).

| case | native Metal | CubeCL plane | CubeCL plane + cache | CubeCL WGSL-style + cache | plane / native | **plane + cache / native** | bits (plane + cache vs native) |
|---|---|---|---|---|---|---|---|
| river f32 | 0.0667 | 0.0833 | 0.1151 | 0.1177 | 1.25 | **1.72** | identical |
| river li | 0.0634 | 0.0740 | 0.0968 | 0.1173 | 1.17 | **1.53** | identical |
| river_big f32 | 0.1427 | 0.2407 | 0.2291 | 0.3043 | 1.69 | **1.61** | identical |
| river_big li | 0.1454 | 0.2239 | 0.2179 | 0.2561 | 1.54 | **1.50** | identical |
| river_wide f32 | 0.1120 | 0.1973 | 0.1929 | 0.2286 | 1.76 | **1.72** | identical |
| river_wide li | 0.1120 | 0.1798 | 0.2163 | 0.1971 | 1.61 | **1.93** | identical |
| river_polar f32 | 0.1256 | 0.1409 | 0.1429 | 0.0485 | 1.12 | **1.14** | identical |
| river_polar li | 0.1340 | 0.1419 | 0.1410 | 0.0424 | 1.06 | **1.05** | identical |
| turn f32 | 2.9806 | 4.1329 | 3.9638 | 5.1255 | 1.39 | **1.33** | identical |
| turn li | 2.6582 | 3.7745 | 3.6351 | 4.8498 | 1.42 | **1.37** | identical |

- Native Metal is the fastest in every case that matters: CubeCL with plane reductions is 1.06-1.76x slower.
- The kernel cache doesn't help on the Mac (plane + cache vs plane: within noise, or slower), so it stays off.
- The bits are identical to native in every case (f32 and li) for the plane paths.
- river_polar is the outlier. The WGSL-style path ran 0.044-0.049 ms, against 0.125 for the subtree kernel, with
  the same bits in f32 (li: gain 0.7363 vs 0.7389 % pot, a different reduction order). The router puts that spot
  (9 / 5 hands) on the breadth-first kernel (0.055, results/gpu_subtree_2026-12-18), so the real gap is 1.1-1.2x on
  a launch-bound two-node tree. The CPU, at 0.0012, is 40x faster than either. Nothing to port
  (results/gpu_speed_2026-12-20).
- Since results/gpu_speed_2026-12-20, rivers and turns run on the breadth-first Metal kernel by default, which is
  faster again than `metal_sub`.
