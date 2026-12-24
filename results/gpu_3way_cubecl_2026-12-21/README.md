# 3-player postflop on CubeCL: CUDA against the CPU (2026-12-21)

**On an RTX 3090, a whole 3-player solve with set-up runs 3.6x (turn), 2.9x (flop) and 3.9-4.6x (label trees) as fast
as on 6 threads of a Ryzen 7 5800X. A river runs slower on the GPU (0.56x).** Those 6 threads are all the rented
container had (quota 6.8 CPUs of an 8-core chip): a fuller CPU narrows every ratio on this page, and none of them
compares the card with the Mac.

All spots are chip EV with no ante (postflop; the dead money is in the pot) and are defined in
`crates/theta-postflop/examples/gpu3_common/mod.rs`. Raw files, machine record, commits and pod costs:
[raw/PROVENANCE.md](raw/PROVENANCE.md).

## Whole solves

The same iterations from a new game on both sides, so the accuracy reached is comparable: the last two columns are the
largest best-response gain, measured by the CPU's own check for both. GPU time = set-up + iterations + write-back;
the kernel compile (once per process) is left out.

| Spot | Decisions | Iterations | GPU (set-up) | CPU, 6 threads | GPU speed | Gain, GPU | Gain, CPU |
|---|---|---|---|---|---|---|---|
| river | 65 | 500 | 1.03 s (0.00) | 0.58 s | **0.56x** | 0.0037 | 0.0038 |
| turn | 10,410 | 200 | 6.21 s (0.17) | 22.36 s | **3.60x** | 0.0856 | 0.0867 |
| flop | 852,621 | 60 | 66.8 s (4.75) | 197.0 s | **2.95x** | 0.0880 | 0.0892 |
| label | 172,914 | 60 | 62.2 s (3.04) | 243.8 s | **3.92x** | 0.1004 | 0.1011 |
| label_wide | 172,914 | 60 | 84.4 s (3.99) | 387.8 s | **4.59x** | 0.2132 | 0.2335 |

Gains in chips; the pots are 9 (river), 12 (turn) and 10. EVs agree within 0.0011 chips, 0.0030 on `label_wide`. One
run each, made just before the double-float product fix below; the fix leaves the turn's speed unchanged, and these
solves were not repeated after it.

**`auto` takes CUDA from 10,000 decisions**: the smallest tree measured to win has 10,410, and nothing was measured
between 65 and that.

`label` is the leaf-net label tree: flop 33 %, turn and river check or all-in, all-in raises, cap 2, 16-bit storage.

## Seconds per iteration

Three runs of each on the GPU (median), one on the CPU, over the first iterations (200 river, 20 turn, 5 flop, 3 label).
Later iterations cost both sides more on the flop and label trees, so the whole solves above are the ones to use.

| Spot | GPU, double-float | GPU, f32 | CPU, 6 threads | CPU, 1 thread | GPU / 6 threads |
|---|---|---|---|---|---|
| river | 0.0021 | 0.0009 | 0.0020 | 0.0080 | 0.9x |
| turn | 0.036 | 0.010 | 0.101 | 0.499 | 2.8x |
| flop | 0.78 | 0.22 | 1.80 | 9.29 | 2.3x |
| label | 0.74 | 0.25 | 2.70 | 14.4 | 3.7x |
| label_wide | 1.03 | 0.35 | 4.55 | 25.6 | 4.4x |

Double-float costs 2.3-3.5x an iteration on the GPU. It stays on: see "f32 sums".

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

CUDA with the fix below, every test of the shared 3-way checks (`raw/rtx3090/raw/contraction/tests_fixed.txt`), 12 of 12:

- **Terminals** against the CPU's `Terminal::eval`, largest error relative to the terminal's largest value: river
  3.3e-8, turn (22,338 checked) 9.3e-9, blocked-combo stress spot 1.1e-7. CubeCL's Metal runtime on the Mac gives the
  same three numbers.
- **Solves** agree with the CPU directly, or by principle 8's contract (docs/ARCHITECTURE.md) where 3-player CFR
  amplifies the last bit: no further from a 10x reference than CPU runs under a 1e-6 perturbation, plus 25 %. River: EVs
  0.44 % of the pot from the reference, the CPU's band 0.41. That is outside the band and inside the allowance.
- **Same bits run to run** on a device. Not the same bits as the CPU or another device.

### The product bug (fixed in f5039a2)

CubeCL's CUDA backend lets the compiler fuse `*` with a later `-`. In a double-float product that counted the rounding
error twice: 1.1 squared came back as 1.21 + 2.86e-8 instead of 1.43e-8. The canary then only checked sums, and every
test passed inside its bar; the sign was a worst turn terminal of 1.85e-7 on CUDA against 9.3e-9 on Metal. The product
is now formed with `fma(a, b, 0)`, and the device probe checks products too (`gpu_df_check`). Before and after:
`raw/rtx3090/raw/contraction/`.

### f32 sums (`THETA_GPU3_DF=0`)

The low-memory river solve failed on the old kernel (largest gain 15.6 % of the pot, the CPU's band 10.7) and passed on
the tuned one. **Neither says anything about f32**: on that river 29 of 96 CPU-only runs miss the same bar when their
starting weights move by 1e-6 (`gpu3_low_memory_spread`). Low memory is now checked one iteration at a time there, and
as a whole solve on the small turn. Double-float stays the default; f32's accuracy is not established.

### wgpu: refused, not passed

wgpu on NVIDIA's Vulkan driver loses the low part of a double-float, as it does on Metal, and its own run failed two
tests (`raw/rtx3090/base_kernel/tests_wgpu_df1.txt`). The solver now probes the device and refuses it with the reason;
the router then solves on the CPU. The later wgpu logs end in "12 passed" because every solver test was **skipped** on
the refused device. AMD and Intel: untested; decided by the probe at run time.

### Not tested on CUDA yet

- **The live-hand split** (`term2`, f0a122d: terminals with at most two hands live). Every speed and CUDA number on this
  page is from before it. On CubeCL-Metal it passes 16 of 16 tests, worst terminal 1.6e-11 on the river
  (`raw/mac/tests_split_f0a122d.txt`). Its speed has not been measured anywhere.
- **The current router arms** (`gpu_multiway_route`: `start`, `device_refusal`, the 10,000-decision minimum). An
  earlier version ran on the pod: `gpu` and `auto` solved on CUDA, and an unsupported algorithm and a refused device
  went to the CPU, each with its reason.
- **Ranges that grow from the first player to the last** (`gpu3_cubecl_matches_the_cpu_second_opponent_wider`). In every
  spot run on CUDA they shrink; it passes on CubeCL-Metal.
- **The upload buffer's move** into `gpu_cubecl::CubeBuf` (the same bytes, no kernel change).

## Cost of a label flop

One `label` solve, 60 iterations, to a largest gain of 1.0 % of the pot, one solve at a time:

| Machine | Price | Seconds | Cost per flop |
|---|---|---|---|
| RTX 3090 pod (community) | $0.22/h | 62 (measured) | **$0.0038** |
| 32 vCPUs (`cpu3c-32`) | $0.96/h | 46-91 (**estimate**) | $0.012-0.024 (**estimate**) |

The CPU row scales the measured 244 s on 6 threads to 32 or to 16 such threads (32 vCPUs are 16 cores), assuming the
same speed per thread and perfect scaling, which flatters the CPU. On that estimate the 3090 is 3-6x cheaper.
Community pods vary: two of the three rented for this work had networks too slow to use.

## Reproduce

    scripts/gpu-cloud/runpod.sh launch --gpu "NVIDIA GeForce RTX 3090" --cloud community --ssh --code --minutes 90 --yes
    bash /opt/theta/scripts/gpu-cloud/gpu3way_session.sh all        # in the pod; results in /root/out
    SOLVE=200 gpu3_cubecl_bench turn                                # one whole solve, both sides
