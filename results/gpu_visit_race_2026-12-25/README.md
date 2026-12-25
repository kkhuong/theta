# A race checker for the GPU kernels, and what it found (2026-12-25)

WARP (Windows' software DirectX 12) solves two `visit` kernels wrongly or never ends (`results/gpu_merge_2026-12-24`). A missing barrier in our kernel would look the same, and no tool had looked for one.

## The checker

Built on the branch `theta-gpu-visit-race` (`interp/`, `conv/`), not part of Theta. A capturing build of the tests writes each launch's WGSL and buffers to disk; naga and DXC (CI's 1.8.2502.8) turn the
WGSL into DXIL; `interp` runs that DXIL on the host, one thread after another between two barriers: forward, in reverse and shuffled. It reports

- two threads on one word between two barriers, one of them writing (workgroup memory and buffers apart: a barrier that covers workgroup memory only does not order buffers);
- groups of one launch that write what another reads; reads of memory or registers nobody wrote; accesses out of bounds; barriers that not every thread reaches;
- orders that give other bits, and the distance to what software Vulkan wrote.

**Does it see a missing barrier?** 30 barriers were taken out one at a time: 22 were reported, the other 8 are never reached by those launches. **What it cannot say:** anything about code a launch does not
reach, or about what a driver's compiler makes of the DXIL.

## Findings

**1. The two WARP kernels are clean.** `visit` and `flat`, bunched and plain, as they are and with workgroup memory filled: no finding, and the values of software Vulkan (the same bits, or rounding).

**2. A real gap in the packed rows (8-bit and 16-bit), fixed.** In `encode8` and `encode16` every thread reads the row's old scale from a buffer, and thread 0 then writes the new one. The barrier between them
covered workgroup memory only (`sync_cube` on Vulkan, DX12 and Metal; `mem_threadgroup` in the native Metal kernel), so nothing ordered the buffer. CUDA's barrier orders both. No stored result is known or likely
to be wrong: what a thread reads goes into the maximum it hands over at that same barrier. Now `sync_storage()` and `mem_threadgroup | mem_device`.
Checked after the fix on software Vulkan: `cut_and_flat_keep_the_bits` captured again, 98 kernels in 530 launches, each launch run for a budget of steps: no race left, every order agrees; the packed codes are
at most one step from software Vulkan's. What it still lists is the order in which threads add their bits to one packed word, which changes nothing. The 8-bit, 16-bit, encoder and readback tests pass (25).

**3. The 3-way kernels: no finding** (`rm`, `down`, `term`, `term2`, `pairs`, `up`, `tie`, in single precision; 345 launches). A first pass had read the group's own number where the kernel asks for the number of
groups (`CUBE_COUNT_X`): the converter did not bind that constant the way wgpu does. Fixed, and all of them run again. `pairs`' suit-twin test fails on software Vulkan with `THETA_GPU3_DF=0`, which no solve uses (EV 0.2022 % of
the pot from the CPU's full tree, bar 0.2): single precision on an unconverged solve, not a wrong kernel. After 160 iterations instead of 40 it is 0.0055 %. In double-float CUDA had 0.05 to 0.07 %. The test's bar is as it was.

**4. The Monte Carlo walk: no finding.** 29 whole launches. Its threads take their places in the log from an atomic counter, so the log's order is theirs; as a set it is the same in every order, and software Vulkan's to the bit.

**5. Future hands (FGS): no finding** in double-float: `search` (44 % of its code reached), `values`, `choose`, `settle`. `choose` writes its list in the order the threads arrive, by design.

**6. Merge 6's kernels: no finding** (`theta-merge-20261225-gpu` 81a3a13e2, with the fix): marginal bunching in the 2-way walks (109 launches) and in the 3-way kernels (233), dead-card rivers with reduced suits, payoffs and locks (67).

These are samples: per kernel and process the launches number 1, 2, 5, 8, 21 and 60, without those with very large buffers.

**Not checked:** double-float in the 3-way kernels and double precision in FGS (software Vulkan refuses the first; the checker computes a double as a float).

**The cost** is to be measured on a Mac and on NVIDIA: `scripts/gpu-encoder-barrier-ab.sh` (16-bit and compact, f32 as control, before against after, the same bits expected).

## The barriers of the native Metal kernels, read by hand

The checker cannot run MSL. Read for one question: does a barrier cover the memory that the next step reads? (Lines as of this fix.)

| Kernel | Barriers | Verdict |
|---|---|---|
| `gpu_subtree.rs` (the one Theta solves with) | 207, 238, 252, 283, 769: threadgroup | right: what follows reads threadgroup memory only |
| the same, `encode8` and `encode16` | 439, 505: were threadgroup, now device too | **the gap above**: the row's scale is in device memory |
| the same, orbit rows and mirrored cards | 593, 598, 634, 639: threadgroup | right: the rows they exchange are in threadgroup memory |
| `gpu.rs` `term_tg`, `term_ps` | 291, 297, 430, 459, 469: threadgroup | right: each thread writes only its own hands to the buffer |
| `gpu.rs` `encode_row`, `up8` | 803, 806: threadgroup; 811, 832: both; 968: device | right: the ones before a buffer is read cover it |
| `gpu.rs`, the other kernels | none | right: each thread writes only its own elements |
| `gpu_multiway.metal` `down` | 138, 146, 156, 164, 166: threadgroup | right |
| `gpu_multiway.metal` `term_t`, `pairs` | 292, 314, 394, 585, 609, 623: device | right: their tables are in device memory |
| `gpu_multiway.metal` `rm`, `avg`, `tie`, `up`; `fgs.metal` | none | right: own elements, else atomic counters |
| `mc.metal` | none | read in part: one thread per deal, atomic slots and flag |
| `nash3.metal` | none | not read closely |
