# No WGSL on Vulkan: CubeCL's SPIR-V compiler instead (2026-12-24)

Decided 2026-12-24: WGSL goes on every platform where something better exists. Part 1 is macOS
([mac_no_wgsl_2026-12-24](../mac_no_wgsl_2026-12-24/README.md)). This is part 2, Linux and Windows:

| GPU | before | now |
|---|---|---|
| NVIDIA, build with CUDA | CUDA | CUDA (unchanged) |
| Vulkan: AMD, Intel, NVIDIA without CUDA | WGSL | **SPIR-V**, or refused with the reason; never WGSL |
| DX12: Windows without a Vulkan driver, CI's WARP | WGSL | WGSL, **unchanged: a decision is needed** (below) |

**SPIR-V gives WGSL's answers and is 1.4 to 2.5 times faster** (RTX 4090 through Vulkan, driver 595.112.13, EPYC 75F3). 48 spots, both compilers in
one process, taking turns, medians of 5 runs. Pot 5.5bb, no ante, chip EV, 2-way, f32 with sums:

| | spots | SPIR-V's time / WGSL's: median | range |
|---|---|---|---|
| rivers | 16 | 0.60 | 0.59 to 0.68 |
| turns | 16 | 0.64 | 0.58 to 0.73 |
| flops | 16 | 0.52 | 0.40 to 0.67 |
| rainbow / two-tone / monotone / paired | 12 each | 0.63 / 0.61 / 0.60 / 0.60 | 0.40 to 0.73 |
| 10 / 25 / 50 / 100bb behind | 12 each | 0.65 / 0.61 / 0.60 / 0.59 | 0.40 to 0.73 |

- **Exactness**: after 60 iterations exploitability and both EVs are the same with both compilers to all 5 decimals (% of the pot) on every
  spot, so SPIR-V is exactly as close to the CPU as WGSL was: EVs within 0.30 % of the pot, usually under 0.01 %.
- Examples, ms per iteration, WGSL then SPIR-V: river Kh7d2c5s9h 100bb 0.092, 0.057; turn Kh7d2c5s 100bb 11.7, 7.5; flop Kh7d2c 50bb 16.5, 6.5.
- The flop trees have one bet size a street and no all-in at 50 and 100bb, so those two stacks are the same tree: 12 different flop spots, not 16.
- **3-way**: both compilers fail the double-float probe on this card, so 3-way solves never ran on NVIDIA through Vulkan, before or now.
- Raw: [vulkan_ab.jsonl](../gpu_cloud_2026-12-24_nvidia_geforce_rtx_4090_vulkan_spirv/raw/vulkan_ab.jsonl) and `machine.txt` beside it.

**The test suites on a card** (SPIR-V, RTX A5000): running; the result goes here before review.

## What changed

- **`gpu-cubecl` builds CubeCL's SPIR-V compiler** off macOS (theta-postflop's `Cargo.toml`), so the API, CLI, server and setup
  scripts get it with the feature they already use. The separate feature `gpu-cubecl-spirv` is gone.
- **No silent fall-back.** CubeCL turns to WGSL without a word on a Vulkan driver that lacks the Vulkan memory model with device scope or buffer
  device addresses (Vulkan 1.2 or later has both). Theta now makes the device through CubeCL's own request, refuses such a driver
  with the reason, and checks the compiler CubeCL chose. OpenGL adapters are refused.
- The runtime is called `wgpu-vulkan-spirv` in notes and in the tuning file's fingerprint, so files with WGSL times are measured again.
- The test suites on Linux run SPIR-V (`gpu_cubecl_wgpu_*`) and fail if CubeCL chose WGSL. No bar changed.

## Bounds checks: CubeCL has none on SPIR-V

The rule was that the kernels run with CubeCL's bounds checks. **On SPIR-V the checked launch checks nothing**: a write 64
floats past a buffer changed all 64 floats of the next buffer, and a read past the end returned the neighbour's values.
WGSL on the same device kept both inside. (`theta-gpu-speed-1224` found the same on CUDA by reading the source.)

So Theta's own proof is now required everywhere: `subtree_plan::bounds::check` must show that every buffer index the 2-way kernel computes from a plan
is in range, on every CubeCL runtime, or the solve is refused before anything is launched (as native Metal does). Tests:
`gpu_cubecl_*_broken_plans_are_refused`; `which_checked_launches_check` (by name) measures it on any machine.

**3-way solves on Vulkan go to the CPU for now**, with that reason: their kernel has no such proof on this branch.
`theta-gpu-speed-1224` has one (`gpu_multiway_cubecl::bounds`, required on CUDA). Once it lands, require it on Vulkan and drop the refusal in
`gpu_multiway_route::cubecl_refusal`.

**Also for the preflop kernels** (`theta-preflop-mc-gpu-fixes`, `theta-fgs-gpu`): on SPIR-V, as on CUDA, nothing checks their indices. They
need the same kind of proof before they run on Vulkan.

## Integer and rounding rules

The 8-bit encoder gives the CPU's bits on all 163 rows. The 16-bit rounding differs from the CPU in 30 of 323,800 codes, the same count as with
WGSL (division and multiply-add are not IEEE-exact on either). On software Vulkan every printed exploitability and EV of the suites is the
same with both compilers.

## Decision needed: DX12

CubeCL has no DX12 compiler but WGSL. Nothing was changed there. Removing it would affect:

- **Windows machines whose GPU driver has no Vulkan.** NVIDIA, AMD and Intel drivers ship Vulkan, and Theta already prefers it for the same card, so this is mostly
  virtual machines, remote desktops and very old drivers. They would solve on the CPU with the reason.
- **CI's `gpu cubecl windows-warp` job**: the only GPU test on Windows. WARP is DX12 only. Without it Windows' GPU path would be
  type-checked but not run; Mesa's lavapipe for Windows (Vulkan) could take its place, not tried.

## AMD's own runtime (HIP / ROCm): what it would take

Not built. CubeCL 0.11.4 has it (`cubecl/hip`, Linux only). It loads ROCm's libraries at run time, so the build needs no ROCm; the user's machine needs ROCm
7 installed. It compiles through the same LLVM compiler as CUDA, so it has no bounds checks either (the plan's proof covers
that), and multiply-adds may fuse as on CUDA. Work: a feature `gpu-cubecl-hip`, `"hip"` before `"wgpu"` in `runtimes()`, the suites and
the double-float probe on a real card, `auto` minimums: about a day plus a rented AMD card. None was in stock on 2026-12-24
(MI300X, $2.39/h). It is worth it only if SPIR-V proves slow or inexact on AMD.

## Not checked

- **No AMD or Intel card**: SPIR-V has run on software Vulkan and one NVIDIA card.
- No real DX12 hardware (unchanged). Nothing on Windows ran; it type-checks.

## Run again

    cargo run --release -p theta-postflop --features gpu-cubecl --example vulkan_ab          # both compilers, any Vulkan card
    scripts/gpu-cloud/runpod.sh run --code --script scripts/gpu-cloud/vulkan_spirv.sh --gpu "NVIDIA GeForce RTX 4090" --cloud secure --minutes 35 --yes

