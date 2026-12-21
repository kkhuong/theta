# 3-player postflop on CubeCL: CUDA against the CPU (2026-12-21)

**On an RTX 3090 a whole 3-player solve, set-up included, takes @TURN@ (turn), @FLOP@ (flop) and @LABEL@ / @WIDE@ (label
trees) as long as on 6 threads of a Ryzen 7 5800X; a river is slower on the GPU.** The rented container had only
those 6 threads (quota 6.8 CPUs of an 8-core chip): a fuller CPU narrows every ratio here, and none of them says how
the card compares with the Mac.

All spots are chip EV with no ante (postflop; the dead money is in the pot) and are defined in
`crates/theta-postflop/examples/gpu3_common/mod.rs`. Raw files, machine record, commits and pod costs:
[raw/PROVENANCE.md](raw/PROVENANCE.md).

## Whole solves

The same iterations from a new game on both sides, so the accuracy reached is comparable: the last two columns are the
largest best-response gain, measured by the CPU's own check for both. GPU time = set-up + iterations + write-back;
the kernel compile (once per process) is left out.

@SOLVES@

`label` is the leaf-net label tree: flop 33 %, turn and river check or all-in, all-in raises, cap 2, 16-bit storage.

## Seconds per iteration

Three runs of each on the GPU (median), one on the CPU, over the first iterations (200 river, 20 turn, 5 flop, 3 label);
later iterations cost the GPU more on the flop and label trees, so the table above is the one to use.

@ITERS@

Double-float costs 2.3-3.5x an iteration. It stays on: see "f32 sums".

## What made it faster

Turn, the same pod, GPU only: 0.083 -> 0.034 s an iteration.

| Change | River | Turn |
|---|---|---|
| Metal's algorithm in `#[cube]`, 128 units a cube | 0.0084 | 0.083 |
| Rank table (one load instead of a binary search per hand and card), 128 units | 0.0046 | 0.056 |
| The same, 256 units | 0.0030 | 0.041 |
| The walk over every hand cut in 32 chunks, 256 units | 0.0022 | 0.034 |

- 512 units suit the river (0.0015 s) but cost the flop tree 1.5x, so 256 is the default.
- No gain: launches without bounds checks (removed again).
- Set-up: flop 15.6 -> 4.8 s, label 11.0 -> 3.1 s, from writing each upload once instead of three times.

## Correctness

@CORRECT@

### f32 sums (`THETA_GPU3_DF=0`)

The low-memory river solve **failed on the old kernel** (largest gain 15.6 % of the pot, the CPU's band 10.7) **and
passed on the tuned one**; the cause was not isolated. The pass is not evidence that f32 is safe.

### wgpu: refused, not passed

wgpu on NVIDIA's Vulkan driver loses the low part of a double-float, as it does on Metal, and its own run failed two
tests (`raw/rtx3090/base_kernel/tests_wgpu_df1.txt`). The solver now probes the device and refuses it with the reason;
the router then solves on the CPU. The later wgpu logs end in "12 passed" because every solver test was **skipped** on
the refused device. AMD and Intel: untested; decided by the probe at run time.

### Routing

`gpu` and `auto` ran on CUDA; an unsupported algorithm and a refused device ran on the CPU, each with its reason
(`gpu_multiway_route`, on the pod).

## Reproduce

    scripts/gpu-cloud/runpod.sh launch --gpu "NVIDIA GeForce RTX 3090" --cloud community --ssh --code --minutes 90 --yes
    bash /opt/theta/scripts/gpu-cloud/gpu3way_session.sh all        # in the pod; results in /root/out
    SOLVE=200 gpu3_cubecl_bench turn                                # one whole solve, both sides
