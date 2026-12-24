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
solve is refused before anything is launched (as native Metal does). Tests: `gpu_cubecl_*_broken_plans_are_refused` (passed on SPIR-V and CUDA). The split sums'
workgroup-memory indices (CubeCL checks those on no runtime, by its source) follow from the shape alone, and the check asks for that shape ("Independent review", 2).
A kernel without a proof is refused on Vulkan with the reason (`theta_runtime::device::unproven_refusal`). That is the 3-way kernel today, so **3-way solves on Vulkan go to the CPU**.
`theta-gpu-speed-1224` has its proof (`gpu_multiway_cubecl::bounds`, required on CUDA); once it lands, require it on Vulkan and drop the refusal in
`gpu_multiway_route::cubecl_refusal`. This branch does not change 3-way on CUDA: that protection comes with `theta-gpu-speed-1224`.

**Suggested order:** `theta-gpu-speed-1224` before or with this branch (3-way on CUDA is unprotected until then); preflop Monte Carlo and FGS may
follow with their CUDA path, but need the proofs below for CUDA just as much as for Vulkan.

## What a proof has to cover for the preflop kernels

Read from `theta-fgs-gpu` 062ec50b6 (it contains `theta-preflop-mc-gpu-fixes`). Both should run at the point of launch, on what was uploaded.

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
`theta-fgs-gpu` 062ec50b6 on software Vulkan: asked for the GPU, both answer on the CPU and say why, and `gpu_only` is an error with the reason; the API's
Monte Carlo and FGS tests 14 passed, theta-runtime 72, Monte Carlo's own kernel tests with SPIR-V 24 (they alone may still run it there); no wgpu for either Mac target.

**Superseded where `theta-preflop-kernel-bounds` is merged** (it brings both proofs and a way round the crash): `merge/resolve_bounds.mjs` instead, no refusal ("Second rehearsal").

**Mind CI after that merge**: the step "The FGS kernel against the CPU (CubeCL on lavapipe)" in `gpu.yml` **fails** (corrected by the review): gpu.yml sets `THETA_GPU_TEST=1`
for every job, and two of its tests then want the device that is refused ("Independent review", 5). FGS's CubeCL kernel is then tested on CUDA cards only, until it has its proof and a way round the crash above.
With `theta-gpu-speed-1224`: `merge/resolve_speed.mjs` ("Independent review", 6).

## Independent review (2026-12-24)

By session_01NocKKNm2HjAXKk63GWdD9M (the branch is session_01NocKKNaNqMwdrLqLT8foJg's), of ab9123dc: what is new after `theta-mac-no-wgsl-review` bec02dd12 and `theta-cuda-bunching-low-memory`
43027ea93, then the commits up to fc60e6edd (item 9). Read and run on Linux with software Vulkan (Mesa 25.2.8 lavapipe; also SwiftShader); no card, no Mac, nothing run on Windows. **The review's own commits are unread.**

**1. Never WGSL on Vulkan: holds.** `postflop_solve` with `auto`, `gpu`, `gpu_only` and `both`; no driver; `THETA_GPU_KERNEL` = wgsl, wgpu, cubecl, metal, spirv; `THETA_CUBECL_RUNTIME` = wgpu, wgsl, cuda, spirv, metal;
`WGPU_BACKEND` = gl, dx12, vulkan; an adapter name that is not there: each ran SPIR-V or gave the CPU (an error with `gpu_only`) with the reason. `both` is refused off the Mac. `theta tune` names
`wgpu-vulkan-spirv`; a tuning file that says `wgpu-vulkan` is not used and measured again. `postflop_report` runs SPIR-V with `gpu`; without a
GPU it solved on the CPU but said `used: gpu` and gave no reason (on main too): fixed, with a test. The server takes the same operations (read, not run); Play has no GPU path. CubeCL's name for its compiler is read from the same
options its choice is made from (its source), so the check on it is a real one.

**A driver on which SPIR-V is wrong: SwiftShader** (Chromium's Vulkan driver in software). It offers all that CubeCL asks for, and a river was 42.8 % of the pot exploitable after 60 iterations where WGSL on the same driver, SPIR-V on Mesa and the CPU
have 0.28 %. The modules pass Khronos' `spirv-val`, and the driver prints that it meets pointer types it does not know, so this looks like the driver's fault; not proven. `auto` never chose it. Now refused by name. **SPIR-V has still run on
no AMD or Intel card**: a short solve held against the CPU before a device's first use, as FGS does, would catch such a driver; not built.

**2. The bounds proof.** The planted write is repeated: 4096 floats of the neighbours changed with either launch on SPIR-V, 0 with WGSL. `CubeclSolver::launch` is the only place the 2-way kernel starts, the one constructor refuses a plan that fails,
and the plan checked is the one uploaded and is not changed afterwards. Every index was read against the check. It missed, each with a plan that passed and is now refused (`a_plan_the_first_proof_let_through_is_refused`, `indices_past_32_bits_are_refused`):

| index | what was missing |
|---|---|
| the scale of an 8-bit row | the row bit on a chance node, whose `aux` is its weight |
| the byte of an 8-bit row | 32 bits: past 4 GB of compact river rows the product wraps to another row, **without any index out of range**. Reachable on a CUDA card with a real tree; now refused |
| bunching weights, value rows, the plan's table | 32 bits: no tree of today reaches it |
| node cache (off by default) | a last child that ends after its parent; the coefficients of a terminal that is a leaf of the top tree |

No plan the planner builds has the others. **Split sums:** each second half lies a fixed distance after its first (`sweep_floats`, `halves`), so it is in range where the first is, for every range size; one more condition (a float per thread) is now
checked. Nothing is left open there. Not in this code: dead-card rivers (refused by the planner). A run's note said "bounds-checked", which is untrue on SPIR-V and CUDA: it says "plan-checked" now.

**3. 3-way on Vulkan** goes to the CPU with the reason, `gpu_only` is an error. In CI the 3-way step's seven kernel tests print "skipped" on lavapipe, as they did with WGSL (its double-float probe fails): **no CI job runs the 3-way kernel**.

**4. Accuracy on software Vulkan**, 33 spots ([figures](review/spirv_against_cpu.txt), [script](review/spirv_against_cpu.py)); pot 5.5bb, no ante, 2-way, 100 iterations. Largest EV gap to the CPU, % of the pot:

| | spots | largest gap |
|---|---|---|
| rivers, 10 / 25 / 50bb: rainbow, two-tone, monotone, paired | 12 | 0.004 |
| the same at 100bb | 4 | 0.28 (both sides 0.3 to 1.3 % exploitable); three of them after 1,500 iterations 0.003 |
| turns, one of each kind, 12 / 20 / 40 / 100bb | 4 | 0.03 |
| ICM (50 / 30 / 20), unequal stacks 12/40, 60/25, 35/100, 18/45bb | 4 | 0.0002 prize units of 100 |
| exact bunching (two folded players), 20 and 25bb | 5 | 0.001 |
| low_memory, compact, 16-bit, full tree (turns) | 4 | 0.04 (last iterates), else 0.001 |

Flops: only the suites' small ones and the author's 16 on a card. Nodelocks: `gpu_lock_tests` (rivers and a turn) pass. CI's kernel steps on software Vulkan at the final code (2-way, 3-way, router): 56 passed, 3 ignored.

**5. gpu.yml.** `linux-lavapipe` runs SPIR-V, `windows-warp` WGSL on DX12 (rivers only). After the merge with FGS the step "The FGS kernel against the CPU (CubeCL on lavapipe)" **fails: 10 passed, 2 failed** (`cubecl_matches_the_cpu`, `whole_trees_match_the_cpu`),
because the kernel is refused on Vulkan. Not papered over here. Either FGS waits for its proof and a way round Mesa's crash, or its step says that it runs no kernel; the coordinator's call (`theta-preflop-kernel-bounds` was not looked at). Preflop Monte Carlo's step passes (25 passed, on SPIR-V). Answered since by `theta-preflop-kernel-bounds`: "Second rehearsal".

**6. Merge order, rehearsed** on main d352e2042 (tonight's merge): this branch, `theta-gpu-build-goldens-2` e185742cc, `theta-fgs-gpu` 062ec50b6, `theta-gpu-speed-1224` 1902f9ada.

1. This branch: one conflict, `runpod.sh`: the train's side (it names the mirror pair its own way), with this branch's comment in `logs_raw`.
2. Goldens: 18 conflicts. By hand first: ours (the train) in `fast.rs`, `variants.rs`, `multiway/solver.rs`, `gpu_cubecl/tests/solves.rs`, both API goldens, `runpod.sh`'s first; theirs in theta-preflop, `preflop_gpu.rs`, `ops_json.txt`, `runpod.sh`'s second. Then part 1's script, then
   `merge/resolve.mjs`. That script stopped on this tree and left a device file that did not compile; fixed.
3. FGS: first `git checkout --theirs crates/theta-runtime/src/cubecl_device.rs`; ours in the four `Cargo.toml`, `gpu_cubecl.rs` and `runpod.sh`, theirs in the rest but `unsafe_sites.toml`; both scripts again.
4. GPU speed: `node results/no_wgsl_2026-12-24/merge/resolve_speed.mjs`. It asks for the 2-way proof on every runtime (that branch: CUDA only; its 3-way proof is on
   every runtime since 1902f9ada), drops the 3-way refusal on Vulkan for want of a proof (its double-float probe still refuses NVIDIA and Mesa), and turns the test of its new loop from WGSL to SPIR-V,
   where it had not run (`cut_and_flat_keep_the_bits` passes).

On the merged tree (with the speed branch at ca19a88ff; the kernel, cut-and-flat, bunching, nodelock and bounds tests again at 1902f9ada): 2-way kernel, nodelocks, checks and planner 16 + 35 passed, the CubeCL suites passed, the same accuracy spots with the new loop forced: gaps at most 0.28 % at 100bb and 0.02 elsewhere (last iterates 0.07); API goldens in a CubeCL build 8 of 8 (they need the `sqlite3` program); check-arch,
check-docs and both scans clean. Asked for the GPU, preflop Monte Carlo and FGS answer on the CPU and say why, `gpu_only` is an error. `ops_json.txt` is to be recorded again. `theta-cuda-bunching-low-memory` 45dd4f7bb merges into this branch without a conflict.

**7. DX12, exactly** (unchanged by the branch; decided, below). Windows only, and WGSL. The adapter is chosen by kind first, then Vulkan before DX12: a discrete card seen only through DX12 is taken before an integrated one with Vulkan. A Vulkan driver that is refused does not lead to
DX12: the CPU, with the reason. `WGPU_BACKEND=dx12` asks for it. 2-way solves need the plan's proof there too; 3-way asks only the double-float probe; the preflop kernels, once merged, run there without a proof (`unproven_refusal` names Vulkan only) behind WGSL's own protection, which is not measured on DX12.

**8. Builds.** Type-checks with tests: macOS (all GPU features), Windows (CubeCL), Linux CUDA (its LLVM could not be downloaded, so nothing was linked or run). check-mac-gpu, check-arch with the unsafe gate, check-docs, secret and path scans: clean. Clippy's two warnings on changed lines are fixed; 11 compiler warnings in
`gpu_cubecl.rs` ("value assigned is never read", from CubeCL's macro) come from code that is on main. New in a CubeCL build: 7 crates (cubecl-spirv, pliron-spirv, tracel-ash, tracel-rspirv, c2rust-bitfields and its derive, syn 1), MIT, Apache-2.0 or BSD-3-Clause; the program's growth was not measured.
The whole CPU workspace suite with the review's fixes, before fc60e6edd was under them: 1,752 passed, 33 skipped, doctests passed. At the final code again: theta-postflop, theta-study and theta-runtime 414 passed, theta-api's goldens and device tests 15 passed, the macOS and Windows type-checks and clippy on changed lines.
Public CI has not run on this branch.

**9. The commits after ab9123dc** (45dd4f7bb, `theta-mac-no-wgsl-2` c72ef1de6, DX12's decision): tests and text only. The shared one-step check is the reviewed one, moved, and stricter by two things: NaN and rows of another length fail.
The five-iterations-of-one-solver test survives on CubeCL and is new on native Metal. Planted again through it, on the turn Ks7d2c5h with SPIR-V: all weights 0.01 % off; one river's weights 1 and 0.1 %; one hand there 10 and 1 %;
one pair of hands there 50, 10 and 1 %: **8 of 8 caught** (smallest 7.1e-5 of the largest regret, bar 1e-5), and the unplanted run passes. Bars: the river's are unchanged; the native turn's 0.01 and 0.05 at iteration 10 are replaced by the
one-step bar and by the wider converged bars, so a fault in a single step is held tighter than before and the end of a whole solve looser.

**Owed on a Mac**, from `theta/`:

    THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl --lib -- plan_bounds broken_plans gpu_subtree gpu_cubecl_metal gpu_step_check gpu_low_memory_matches
    cargo test --profile fast-test -p theta-postflop --features gpu-cubecl --lib which_checked -- --ignored --nocapture

## Second rehearsal (2026-12-24): the whole GPU merge by script

Start: `theta-merge-train-20261224b` 76b15c1d3, which has `theta-gpu-build-goldens-2`. One command makes every merge commit below and pushes nothing; run it in a scratch worktree, then read the commits:

    results/no_wgsl_2026-12-24/merge/merge_all.sh         # 1 to 4; "merge_all.sh icm": 5 too

| | Branch | Resolved by (`merge/`) |
|---|---|---|
| 1 | `theta-no-wgsl` (this one; rehearsed at 919982bbb) | part 1's script, `resolve.mjs` |
| 2 | `theta-preflop-kernel-bounds` ff811767d (holds `theta-fgs-gpu`) | `resolve_bounds.mjs`, part 1's script |
| 3 | `theta-gpu-speed-1224` 297a005a2 | `resolve_speed.mjs` |
| 4 | `theta-cuda-bunching-low-memory` 9bed22204 | no conflict |
| 5 | `theta-3way-icm-gpu` 82733e9df, optional | `resolve_3way_icm.mjs` |

**`theta-3way-icm-bunching` ba9718ab1 is left out on purpose**: it contains `theta-bunching-default` ed0105c9e, so it would turn bunching on by default before `theta-2way-bunching-baseline` is in.
5 is the part without it: tournament payoffs on the 3-way kernels, bunching refused.

**What git did not report.** Each is in the scripts, with a test where one could be written:

- **Wrong answers in the default 2-way loop** (3). Dead-card rivers gave the table of hand permutations 7 rows a player; the speed branch's second copy of the walk (`flat.rs`) still counts 6, so the second player's hands were the wrong ones
  in suit-reduced trees. Two dead-card cases added to `cut_and_flat_keep_the_bits`: it fails with the 6 put back and passes with the fix.
- **A kernel without a proof** (3). `tie` (3-way suit twins, on the train) is younger than the speed branch's 3-way proof, which left it out. Added; 4 broken tables are refused.
- **Another one** (5): `pairs` (tournament payoffs). Added; 5 broken tables, a table one float short and no table at all are refused.
- **An integrated card's memory** (1): the first version of `resolve.mjs` dropped the train's note that such a card uses the computer's memory. Kept now.
- **A test that does not compile** (2): `DeviceInfo` has one field more.
- **A tempting wrong fix** (5): the train gave a folded traverser's payoffs a route of their own, `Route::Folded`. Adding only `{ .. }` to `Route::Semi` compiles and leaves them out: CubeCL then refuses the game, but native Metal has no such check and
  would value those payoffs wrongly.

**Checked on the tree of 1 to 4**, software Vulkan with SPIR-V and `THETA_GPU_TEST=1`; no real card, no rented machine:

- theta-postflop: the CubeCL suite 18 passed, cut-and-flat 1, nodelocks with checks and planner 25, dead-card rivers 3 (and 3 with the new loop forced), features together 5, suit twins 1, 3-way 26 (its double-float kernel tests skip there, as before).
- theta-preflop: Monte Carlo 32 passed, FGS 21 and its reference test program 5. **Both kernels now run on Vulkan**, and gpu.yml's two FGS commands pass, so item 5's failing step is gone.
- theta-api in a CubeCL build: goldens 8 of 8, features together 4, preflop Monte Carlo 12, device 8, report memory 1. (Started without `cargo`, the goldens need `THETA_DEVICE_WARNINGS=off` from `.cargo/config.toml`.)
- Every `device`, `THETA_GPU_KERNEL`, `THETA_CUBECL_RUNTIME` and `WGPU_BACKEND` route again: right answer, the CPU with the reason, or an error under `gpu_only`; SwiftShader is refused.
- macOS and Windows type-checks, check-arch with the unsafe gate, check-docs, path and secret scans: clean.

**With 5**: the same type-checks and scans are clean, the CLI goldens differ in `ops_json` alone. Its kernel ran on software Vulkan only in compensated f32 (`THETA_GPU3_DF=0`, which the
solver itself refuses): `pairs`' terminals within 5.8e-6 of the CPU's, its planted faults caught, batches, rivers, streets and single steps pass, and so do the chip-EV 3-way tests, except two:

- `gpu3_cubecl_pairs_suit_twins` (EV 0.2022 % of the pot apart, bar 0.2000) and the low-memory half of `gpu3_cubecl_suit_twins_keep_one_strategy` (gain 0.92 %, bar 0.71). Both compare solves stopped at 40 iterations with bars meant for double-float sums. Run longer, the gaps
  go: 0.009 % at 200 iterations, and 0.17 % (bar 1.25) at 160. So rounding before convergence, not the merge; they must still pass at 40 on a CUDA card. CI does not set `THETA_GPU3_DF`, so they skip there.

**Tournament payouts with bunching on a GPU build: never solved without the weights.** The plan every 3-way kernel is built from refuses bunching before a device is asked for. Two tests come with the script: `bunching_is_never_solved_without_its_weights` (router, plan and kernel, ICM and chips) and
`tournament_payoffs_with_bunching_stay_on_the_cpu` (the operation, seven payout models): `gpu` and `auto` give the CPU's answer with the weights and the reason, `gpu_only` an error. With the refusal taken out, both fail. `theta-3way-icm-bunching` replaces them when it comes.

**Run again with newer tips**: train bc977374, `theta-preflop-kernel-bounds` 1d89dd45 (its review's changes). The scripts apply unchanged, all five steps, and take the two preflop refusals out themselves. On that tree: Monte Carlo 34 passed, FGS 24 and its reference program 5,
theta-runtime 74, check-arch and the unsafe gate clean. The postflop and API suites were **not** run again: the bounds branch does not touch their code, but the train does (13 files under `crates/` since 76b15c1d3), so they are owed on the real merge.

**Left to the merge:** record `ops_json.txt` again (`GOLDEN_UPDATE=1 GOLDEN_FILTER=ops_json cargo test --profile fast-test -p theta-cli --features gpu-cubecl --test golden_cli`); the whole CPU workspace suite and public CI; a CUDA card for `tie`, `pairs` and
the new loop with dead-card rivers; a Mac for the Metal kernels. `theta-preflop-kernel-bounds` was merged and run here; its review is in its own README.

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

