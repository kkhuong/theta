# The wgpu kernel's wrong river_polar answer on NVIDIA driver 595: found and fixed (2026-12-20)

The CubeCL evaluation (results/gpu_cubecl_2026-12-20, branch theta-gpu-cubecl) found it: on secure RTX 4090 pods
with NVIDIA driver 595.112.07, the hand-written WGSL kernel (`gpu_wgpu`) answered river_polar (KcQd7h4s2c, KK,65s
vs QQ, pot 100, stack 100) at 78.57 % of the pot against the CPU's 0.0046 %. It was deterministic, in f32 and
low_memory. Driver 580.173.02 was right, and so was CubeCL's port of the same kernel.

**Ante structure:** none. Postflop, no ante, the dead money in the pot (100).

## Bisection

One secure RTX 4090 pod: image nvidia/cuda:12.8.1-base-ubuntu24.04, driver 595.112.07, 25 minutes, $0.37 (ledger).
`wgpu_bench river_polar 500 plain f32`, CPU 0.0611 % of the pot, each variant through a temporary switch:

| variant | GPU % pot |
|---|---|
| bounds-checked shader (main's default) | **78.57** |
| unchecked shader (`create_shader_module_trusted`, no runtime checks) | 0.0612 |
| checked, workgroup memory zero-initialised | 78.57 |
| checked, every sweep's workgroup rows poisoned with NaN first | 78.57 (no NaN: nothing unwritten is read) |
| checked, a barrier at every sweep's start / one set of sweep rows / 1 or 5 units | 78.57 |
| runtime checks one at a time: bounds checks only | **78.57** |
| loop bounding only / integer-division checks only | 0.0612 |
| checked, storage buffers padded to 16-4096 bytes | 78.57 |
| checked, workgroup arrays W, T1, CT, flags, the row type, `path` padded by 4 | 78.57 |
| checked, the private array `buf: array<Row, AMAX>` padded by 4 | **0.0612** |

So it was not uninitialised workgroup memory, which was the first suspicion. The fault is the driver's compile of the
bounds-checked access to the walk's nested private array `buf: array<array<f32, HPT>, AMAX>`. river_polar has AMAX 2
and HPT 1. `shader_bounds` and the tests show every index in range, and Metal, lavapipe, WARP and driver 580 all
agree with the CPU. That points to a driver 595 miscompile.

## The fix (branch theta-wgpu-buffix)

- `buf` is flat, `array<f32, AMAX * HPT>`, with child a's hand q at `a * HPT + q`. On driver 595, river_polar is then
  right with both shaders: f32 0.00463 % against the CPU's 0.00460 %, li 0.729 % against 0.744 %. The kernel's whole
  test suite passes there (`THETA_GPU_TEST=1`, 9 tests). The bits are unchanged on the M3 Pro.
- New test `wgpu_matches_the_cpu_kernel_on_tiny_ranges`: the river_polar spot against the CPU.
- New debug pass `POISON` with the test `wgpu_reads_no_unwritten_workgroup_memory`. Each sweep's workgroup rows are
  filled with NaN before use, and the test asserts the same bits as the plain kernel, so a read of workgroup memory
  the sweep did not write would fail it. It passes on the M3 Pro and on driver 595.
- Not verified on driver 580: the Runpod budget is frozen. The change is a re-layout of a private array, and 580 was
  already right.
- Upstream: worth a report to NVIDIA (or a naga issue, if naga's SPIR-V for the checked nested access turns out to be
  at fault). Not filed.
