# No WGSL on Vulkan: CubeCL's SPIR-V compiler instead (2026-12-24)

Decided 2026-12-24: WGSL goes on every platform where something better exists. Part 1 is macOS
([mac_no_wgsl_2026-12-24](../mac_no_wgsl_2026-12-24/README.md)). This is part 2, Linux and Windows:

| GPU | before | now |
|---|---|---|
| NVIDIA, build with CUDA | CUDA | CUDA (unchanged) |
| Vulkan: AMD, Intel, NVIDIA without CUDA | WGSL | **SPIR-V**, or refused with the reason; never WGSL |
| DX12: Windows without a Vulkan driver, CI's WARP | WGSL | WGSL written by CubeCL, unchanged (decided, below) |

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

**The test suites on a card**: NVIDIA L4 (driver 595.112.13), final code, SPIR-V: 30 passed, 0 failed
([raw](../gpu_cloud_2026-12-24_nvidia_l4_vulkan_spirv/raw/tests_vulkan.txt)); device choice, 3-way and double-float tests pass too (3-way solves are refused, below).
An earlier run on an RTX A5000 had 30 passed and 1 failed: exact bunching on Ks7d2c5h, low_memory, iteration 10 (9.142 against the CPU's 9.260 % of the pot, bar 0.01). That is the
comparison `theta-cuda-bunching-low-memory` (43027ea93) had already explained on CUDA and replaced: rounding decides a tie there. Its new test, merged here,
compares single steps from the CPU's own state (bar 1e-5 of the largest regret) and converged solves, and passes with SPIR-V on the L4. That test change is
not from this branch; its own review (45dd4f7b, merged here too) found it catches more than the old one.

## What changed

- **`gpu-cubecl` builds CubeCL's SPIR-V compiler** off macOS (theta-postflop's `Cargo.toml`), so the API, CLI, server and setup
  scripts get it with the feature they already use. The separate feature `gpu-cubecl-spirv` is gone.
- **No silent fall-back.** CubeCL turns to WGSL without a word on a Vulkan driver that lacks the Vulkan memory model with device scope or buffer
  device addresses (Vulkan 1.2 or later has both). Theta now makes the device through CubeCL's own request, refuses such a driver
  with the reason, and checks the compiler CubeCL chose. OpenGL adapters are refused.
- The runtime is called `wgpu-vulkan-spirv` in notes and in the tuning file's fingerprint, so files with WGSL times are measured again.
- The test suites on Linux run SPIR-V (`gpu_cubecl_wgpu_*`) and fail if CubeCL chose WGSL. No bar changed.

## Bounds checks: CubeCL has none on SPIR-V, and none on CUDA

Theta's kernels were meant to run with CubeCL's checked launch. Measured with a planted write of 4096 floats just past a buffer
(`which_checked_launches_check`), floats changed in the neighbouring buffers:

| runtime | device | checked launch | unchecked launch | so "checked" |
|---|---|---|---|---|
| SPIR-V on Vulkan | NVIDIA L4 | 4096 | 4096 | **checks nothing** |
| SPIR-V on Vulkan | software Vulkan (Mesa) | 4096 | 4096 | **checks nothing** |
| CUDA | NVIDIA L4 | 4096 | 4096 | **checks nothing** |
| WGSL on Vulkan | NVIDIA L4 | 0 | 0 | nothing gets out, with either launch: WGSL's own protection, not CubeCL's |
| WGSL on Vulkan | software Vulkan (Mesa) | 0 | 0 | the same |
| CubeCL Metal | not measured: needs a Mac | | | open (command below) |
| WGSL on DX12 | not measured | | | open |

**What relies on it on main** (5b176dfe8):

| kernel | launch on main | CUDA | WGSL on Vulkan | CubeCL Metal |
|---|---|---|---|---|
| 2-way postflop (`gpu_cubecl.rs`) | checked; `bounds::check` runs only for the opt-in unchecked launch | **unprotected** | protected by WGSL | unknown |
| 3-way postflop (`gpu_multiway_cubecl.rs`) | checked, no proof exists | **unprotected** | solves refused on NVIDIA and Mesa (double-float probe); else protected by WGSL | unknown |
| double-float probe (`gpu_df_cube.rs`) | checked, fixed sizes, one index per thread | no index from data | the same | the same |

"Unprotected" means a planner bug would write into another buffer without an error. No such bug is known: every plan
the suites and the 48 spots build passes the proof. Not on main yet, the same on CUDA: preflop Monte Carlo and FGS.

**Here:** `subtree_plan::bounds::check` must show that every buffer index the 2-way kernel computes is in range, on every CubeCL runtime, or the
solve is refused before anything is launched (as native Metal does). Tests: `gpu_cubecl_*_broken_plans_are_refused` (passed on SPIR-V and CUDA). Not covered by it: the
workgroup-memory indices of the split sums (CubeCL checks those on no runtime, by its source).
A kernel without a proof is refused on Vulkan with the reason (`theta_runtime::device::unproven_refusal`). That is the 3-way kernel today, so **3-way solves on Vulkan go to the CPU**.
`theta-gpu-speed-1224` has its proof (`gpu_multiway_cubecl::bounds`, required on CUDA); once it lands, require it on Vulkan and drop the refusal in
`gpu_multiway_route::cubecl_refusal`. This branch does not change 3-way on CUDA: that protection comes with `theta-gpu-speed-1224`.

**Suggested order:** `theta-gpu-speed-1224` before or with this branch (3-way on CUDA is unprotected until then); preflop Monte Carlo and FGS may
follow with their CUDA path, but need the proofs below for CUDA just as much as for Vulkan.

## What a proof has to cover for the preflop kernels

Read from `theta-fgs-gpu` 062ec50b7 (it contains `theta-preflop-mc-gpu-fixes`). Both should run at the point of launch, on what was uploaded.

**Monte Carlo (`mc_gpu/cubecl_backend.rs`, `walk`): nearly done.** `Plan::check` and `Snapshot::check` already cover nodes, children, ends, equities, combos,
regrets, exploration and stack depth. Missing:

1. **The plan that was uploaded is the plan that was checked.** `run` compares only the serial and checks the snapshot; `Plan`'s fields are public, so one changed after `prepare`
   launches unchecked. Check in `run`, or keep the lengths and shape with the uploaded tables.
2. **The evaluator's table**: `hashoff[k] >> 18 == k` for all 64 entries. Then `sig ^ hashoff[sig >> 18]` is under 2^18 for any hand, inside the 131,072 words. True of today's table; `check` looks at its length only.
3. **32-bit products**: `deals * seats` (`out_ev`) and `capacity * stride` (`log`) at most 2^32, as the kernel multiplies in u32; and `ctl`'s entry counter must not wrap in one launch.
4. **The per-thread scratch arrays**, which CubeCL checks nowhere: compile-time asserts that 10 seats, 5 cards on each of 15 extra boards, 15 x 10 strengths and the two card sets fit
   `HANDS .. ME` without overlap; that a card is under 52 wherever it indexes suits and ranks; that `wv` has `2 * dmax * amax`.
5. A test that breaks each field of a valid plan and expects a refusal, as `broken_plans_are_refused` does.

**FGS (`fgs/gpu/cubecl_backend.rs`, `choose`, `search`, `settle`, `values`): no proof yet.** It has to show, for 2 to 15 players (all can be enumerated once per `Shape`):

1. **Search definitions**: every `(i, jj, kk)` of `ix` gives seats under `n`, and call and overcall numbers under `searches`; no `n - i - jj - 2`, `ix[..] - n` or `slot - n - pairs` goes below 0 in u32
   (it would wrap into a huge index or loop).
2. **Thresholds are 0 to 168, in every round.** They come back from the kernel and index the tables: the first ones (host, fixed ones too), every `answer` (the search stops before 169), and
   `settle`'s average (needs `step` and `keep` in [0, 1] with a sum of at most 1 after rounding, and no NaN). `& 255` alone allows 255.
3. **Tables**: with 168 as the largest threshold, `pair_row + 3`, `TAB_CUM + t` and `TAB_TRIPLE + 14 * row + 13` stay under `TABLE_LEN`, doubled for double-float (`load` reads `2i + 1`);
   `arg_wide` halves the length for f64.
4. **Equities**: `(hand / 32 * size + e) * 32 + hand % 32` under `groups * size * 32`, with the largest `e` of one-, two- and three-way ends equal to `size - 1`.
5. **Lists and counters**: `first + s` under `searches * rounds`; each counter used in one round only and zeroed, so a search lists at most `hands` hands; `list` is not set on creation, so only the first `count` entries may be read.
6. **The grid**: threads run past the last element (rounded up to 64, and again when the grid gets a second row): every kernel must test its position before any other buffer read. `elements`, `hands * n` and the doubled indices fit u32.

`icm_probe` (a benchmark kernel) needs the same or must stay out of shipped builds.

**FGS also crashes software Vulkan with SPIR-V** (segfault in 5 of its unit tests, both on their own and together; Mesa 25.2.8). Traced in a debugger: Mesa reads `ix[i * n + jj - 1]`, index -1, in a loop turn in which
no thread is active (mask 0). By the kernel's own logic that read never happens, so this is the driver, not a wrong index. WGSL hid it. A real card may behave otherwise; not
tried. Its authors need a way round before CI can run it on SPIR-V.

## Integer and rounding rules

The 8-bit encoder gives the CPU's bits on all 163 rows. The 16-bit rounding differs from the CPU in 30 of 323,800 codes, the same count as with
WGSL (division and multiply-add are not IEEE-exact on either). On software Vulkan every printed exploitability and EV of the suites is the
same with both compilers.

## Merging

`theta-preflop-mc-gpu-fixes` and `theta-fgs-gpu` move the device choice to `theta-runtime/src/cubecl_device.rs`, with WGSL. **Resolved and tried: `merge/resolve.mjs`**, in `theta/` after the
conflicted merge and after part 1's script:

    node results/mac_no_wgsl_2026-12-24/merge/resolve.mjs && node results/no_wgsl_2026-12-24/merge/resolve.mjs

It moves this branch's SPIR-V device there (their f64 probe kept), builds `wgpu-spirv` in the three crates, and **refuses both preflop kernels on Vulkan with
the reason**, so those calculations run on the CPU there. Tried with
`theta-fgs-gpu` 062ec50b7 on software Vulkan: asked for the GPU, both answer on the CPU and say why, and `gpu_only` is an error with the reason; the API's
Monte Carlo and FGS tests 14 passed, theta-runtime 72, Monte Carlo's own kernel tests with SPIR-V 24 (they alone may still run it there); no wgpu for either Mac target.

**Mind CI after that merge**: the step "The FGS kernel against the CPU (CubeCL on lavapipe)" in `gpu.yml` stays green (19 passed here) but no longer runs the kernel: its device tests skip
when the device is refused, unless `THETA_GPU_TEST=1`. FGS's CubeCL kernel is then tested on CUDA cards only, until it has its proof and a way round the crash above.
With `theta-gpu-speed-1224`: not tried.

## DX12 keeps CubeCL's WGSL

Decided 2026-12-24: **no hand-written WGSL; WGSL that CubeCL generates is fine.** So DX12 stays as it is: CubeCL has no other compiler for it.
Checked the same day: no `.wgsl` file and no WGSL shader text in this branch, on main or in the open GPU branches (the hand-written kernel went on 2026-12-22, 893628db3).
24 older unmerged branches still hold that file unchanged from before its removal, so merging them does not bring it back.

What removing WGSL from DX12 would have affected:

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

- **No AMD or Intel card**: SPIR-V has run on software Vulkan and three NVIDIA cards (RTX 4090, RTX A5000, L4).
- No real DX12 hardware (unchanged). Nothing on Windows ran; it type-checks.

## Run again

    cargo run --release -p theta-postflop --features gpu-cubecl --example vulkan_ab          # both compilers, any Vulkan card
    cargo test --profile fast-test -p theta-postflop --features gpu-cubecl --lib which_checked -- --ignored --nocapture   # the bounds table; on a Mac: CubeCL Metal
    scripts/gpu-cloud/runpod.sh run --code --script scripts/gpu-cloud/vulkan_spirv.sh --gpu "NVIDIA GeForce RTX 4090" --cloud secure --minutes 35 --yes

