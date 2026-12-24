# The new cut and the fused 3-way terminals on Metal: on by default (2026-12-24)

Branch `theta-gpu-speed-metal-on`. **Owner's decision, 2026-12-24, given in the coordinating session** ("Turn on the faster GPU code for Macs by
default?", with these figures: "yes"): both are on by default on Macs.

Measured on an M3 Pro (14 GPU cores, macOS 26.5.1), quiet, `scripts/gpu-metal-ab.sh` at 8e276416, three rotated runs a side, milliseconds per
iteration, medians. Raw: `raw/mac/` on `theta-mac-checks-1224` (2f3d39dc). **Ante structure**: none, postflop with the dead money in the pot.

| spot (subtree kernel, f32 unless said) | old | new | faster |
|---|---|---|---|
| flop Kh7d2c, 3.5 pots behind | 151 | 89.6 | 1.69x |
| the same, 16-bit | 171 | 96.4 | 1.77x |
| flop 9h8h5d, half a pot | 18.3 | 11.4 | 1.60x |
| flop Ah9h5h, 2 pots | 83.2 | 49.3 | 1.69x |
| flop KsKd5h, 8 pots | 152 | 88.6 | 1.71x |
| flop 6c5d4h, 2 pots | 86.8 | 54.4 | 1.60x |
| turns, 4 boards, half a pot to 8 pots | 1.16 to 4.16 | 0.98 to 3.74 | 1.11 to 1.18x |
| turn Kh7d2c5s, low_memory, 16-bit | 3.49, 4.02 | 3.06, 3.60 | 1.14x, 1.12x |
| river | 0.0806 | 0.0797 | even (runs overlap) |
| 3-way river | 9.22 | 2.58 | 3.57x |
| 3-way turn | 67.1 | 59.3 | 1.13x |

On the 14 faster spots every new run beat every old one. Exploitability and EV agree to every digit printed. Tests on that Mac:
129, 129 (tiers on) and 37 (fused on) pass, none fail.

## What the owner should know

- **The 2-way gain reaches few solves today.** Normal 2-way turns and flops on a Mac run on the other Metal kernel (breadth-first), which was
  faster until now. The new cut helps 16-bit solves, trees too large for the breadth-first kernel, and small rivers not at all.
- **Worth measuring next**: the subtree kernel used to run flops at 0.63 to 0.67x of the breadth-first kernel's speed. At 1.6 to 1.8x that is
  about level, with a sixteenth of its working memory. The two were not timed against each other; the routing is unchanged.
  `scripts/gpu-metal-kernels.sh` times them, and the CPU.
- **3-way**: `auto` still keeps 3-way solves on the CPU on Macs (whole solves were never measured there), so the gain is for `device: "gpu"`.
- **Memory**: the 3-way turn's GPU buffers grow from 209 to 396 MB.
- **Only an M3 Pro was measured.** The core count comes from the I/O registry (`gpu-core-count`, read once a process). It only shapes the
  cut and never changes an answer, on 7 cores or 80: a wrong count costs speed, not correctness. Where it cannot be read, 10.

## What the branch changes

- Tiers on in `SubtreeSolver::build`, for the Mac's own core count (`sysinfo::gpu_cores`; 10 where the system does not say).
  `THETA_METAL_TIERS=0` is the old cut. The CPU and GPU split keeps its cut.
- Fused terminals on in `gpu_multiway_plan::build` (CubeCL on a Mac too). A tree whose buffers would then pass half the GPU's working set is
  planned depth by depth, instead of being refused. `THETA_GPU3_FUSE=0` turns it off.
- `theta tune`'s files are stale in every GPU build (`gpu_kernels` in the fingerprint): their CPU / GPU choices were measured with the old kernels.
- There is no 3-way GPU memory estimate to correct: the solver counts its own buffers before it allocates them.

**To go back**: revert the commit, or set the two variables.

**Not checked**: these defaults have not run on a Mac (the same code ran there with the variables set). The core count reader's call is
type-checked for macOS only; its parsing and the fallback for large 3-way trees are tested on Linux. Any other Mac, and any 3-way flop on Metal, are unmeasured.
