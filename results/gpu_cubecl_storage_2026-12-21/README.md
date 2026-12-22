# GPU storage parity: 16-bit, compact and exact bunching (2026-12-21)

16-bit storage now runs on native Metal and on CubeCL (CUDA, and Vulkan / DX12 through wgpu). Compact storage and exact
bunching now run on CubeCL too. Before this, a big tree that `storage: "auto"` put in 16-bit could not use the GPU.
Node locks are in results/gpu_parity_2026-12-21; both are merged on this branch.

**Ante structure**: none. Every spot starts postflop with the pot as dead money: 1000 chips in the bench spots
(Kh7d2c5s9h and its turn Kh7d2c5s), 100 in the test spots (Ks7d2c5h9s, Ks7d2c5h; stacks 150).

## What was built

- **16-bit storage** on the native Metal subtree kernel and on CubeCL, with the CPU's rounding (`tree.rs` `Packed`):
  regrets to nearest, strategy sums stochastic, `THETA_STOCHASTIC_ROUNDING` honoured. Metal keeps i16 / u16 rows.
  CubeCL keeps an entry's regret and sum in one u32 word, so no two threads write one word.
- **Compact storage** (8-bit river rows) and **exact bunching** on CubeCL. Native Metal already had compact, and its
  breadth-first kernel had exact bunching. The native *subtree* kernel still refuses bunching.
- Refused with the reason, and solved on the CPU: 16-bit with bunching, 16-bit with node locks, 16-bit on
  `device: "both"`, separable / marginal bunching.

## Correctness

The bar (docs/ARCHITECTURE.md, principle 8): a GPU solve tracks a CPU solve about as closely as a second CPU solve with
other rounding does.

| runtime | 16-bit rounding of a row | 8-bit encoder | exploitability, river (CPU 0.07101, CPU with other rounding 0.07113) | turn (CPU 0.08989, other rounding 0.08996) |
|---|---|---|---|---|
| native Metal, M3 Pro | the CPU's bits, all rounding modes | the CPU's bits | 0.07110 | 0.09010 |
| CubeCL, native Metal, M3 Pro | the CPU's bits | the CPU's bits | 0.07105 | 0.08979 |
| CubeCL, CUDA, RTX 4090 | the CPU's bits (0 of 161,900 differ) | the CPU's bits (0 of 163 rows) | 0.07105 | 0.08979 |
| CubeCL, wgpu Vulkan, RTX 4090 | 74 of 161,900 differ | 117 of 163 rows differ | 0.07109 | 0.08983 |

Exploitability is in chips. Action frequencies are within 0.004 points of the CPU's in every row.

- **Equal bits are per row, not per solve.** Given the same inputs a row rounds to the CPU's bits. A whole solve does not
  equal the CPU's bits, and is held to principle 8 instead.
- The Vulkan differences were not traced. Those tests report the count and hold the solve to the bar.
- `gpu_check` runs river f32 and 16-bit on every kernel: frequency gaps of at most 0.0004 points (raw/*/gaps.jsonl).
- Compact last-iterate gains are noisy on every device, the CPU included: turn exact compact ended at 17.9 % of the pot
  on the CPU and 8.2 % on CUDA in the bench (raw/pod_rtx4090/raw/runs.jsonl). Compact speeds below are per iteration,
  not time to a given accuracy.

Test runs: the Mac's first run passed 39 of 41 (raw/mac/tests_postflop.txt). The two failures were a routing test that
expected CubeCL to refuse bunching, and a bit-equality test that was too strict (next section). Both were fixed, and the
11 affected tests pass on the merged tip (raw/mac/tests_merged_tip.txt). After the test file was split, a full Mac run
was stopped on purpose at 28 of 58 tests, all 28 passed (raw/mac/tests_after_split_partial.txt); the other 30 did not run
there. On the pod: CUDA 6/6, Vulkan 7/7, `gpu_check`
and the lock tests 9/9.

**Software Vulkan (lavapipe, Mesa 25.2.8, as in CI):** the CI step's tests pass on a CPU pod, 20 of 20, in 305 s, and in
57 s with rivers only (`THETA_GPU_TEST_SPOTS=small`): results/gpu_cloud/pods/j2heuosxki0zk3, tree 652a823. The earlier CI
runs had panicked in the 16-bit solve's set-up. 16-bit exploitability: river 0.07106 (CPU 0.07101), turn 0.08962 (CPU
0.08989). Compact on the small river has the widest gap: 0.1319 there, 0.103 on the other devices, 0.0917 on the CPU, and
the test allows up to 0.1435. The fixed 16-bit solve and the node-lock tests have not run on WARP yet.

### CubeCL-Metal and native Metal: different multiply-add contraction (confirmed)

The two 16-bit kernels do not give equal bits over a solve. Both compilers fuse `a*b + c` into one rounding, but in
different places: CubeCL in its own pass (`InstCombinePass`, which Metal's Safe math does not turn off), native Metal in
Apple's compiler. Fusion was switched off on each side in turn (temporary edits, not committed). Words equal:

| CubeCL fuses | native fuses | variant | river, 1 iteration (of 9,736) | river, 30 | turn, 1 (of 882,544) | turn, 8 |
|---|---|---|---|---|---|---|
| yes | yes | plane + cache | 9,734 | 8,947 | 882,050 | 880,251 |
| yes | no | plane + cache | 9,698 | 3,309 | 881,792 | 592,821 |
| no | yes | plane + cache | 9,700 | 3,304 | 882,286 | 592,774 |
| **no** | **no** | **plane + cache** | **9,736 (all)** | **9,736 (all)** | **882,544 (all)** | **882,544 (all)** |
| yes | yes | plain (the default) | 9,701 | 3,393 | 880,894 | 582,305 |
| no | no | plain (the default) | 9,710 | 3,774 | 881,359 | 554,113 |

- With the plane + cache variant, which is the native kernel's design, contraction is the whole difference.
- The plain variant still differs with fusion off. It computes its prefix sums another way, which is the likely cause;
  that was not isolated.
- Fusion stays on. Each kernel passes the bar on its own, and turning it off was not timed.

### A bug this found

CubeCL's `keep_of` wrote packed codes for every child of any node it visited. At a chance node that is up to 48 writes
into a 3-slot local array. Metal gave the right answers anyway; CUDA stopped with "illegal address" (error 700), and the
first CUDA turn timings were garbage. `compute-sanitizer` found it. Codes are now written only at packed decisions, and
the sanitizer reports 0 errors on the compact and 16-bit solve tests. The CUDA numbers here are from after the fix.

## Speed

Milliseconds per iteration, lower is better.

**RTX 4090 pod**, mean of 3 runs (raw/pod_rtx4090/raw/runs.jsonl). "Vulkan" is CubeCL's wgpu runtime with no optional
features. **CPU model and thread count not recorded**: the last column compares the card with that one rented machine's
CPU. It is not a general GPU speed-up, and another CPU would give other ratios. The CUDA and Vulkan times, and their
ratio to each other, do not depend on it as much, but the machine's CPU still feeds the GPU.

| spot | storage | CPU (model not recorded) | CUDA | Vulkan | that CPU / CUDA |
|---|---|---|---|---|---|
| river | f32 | 0.039 | 0.052 | 0.074 | 0.8x |
| river | 16-bit | 0.089 | 0.059 | 0.118 | 1.5x |
| river | compact | 0.062 | 0.069 | 0.107 | 0.9x |
| river_big | f32 | 0.176 | 0.114 | 0.213 | 1.6x |
| river_big | 16-bit | 0.393 | 0.144 | 0.412 | 2.7x |
| river_big | compact | 0.269 | 0.173 | 0.394 | 1.6x |
| turn | f32 | 1.10 | 0.62 | 1.11 | 1.8x |
| turn | 16-bit | 2.13 | 0.70 | 2.21 | 3.0x |
| turn | compact | 1.62 | 0.85 | 1.98 | 1.9x |
| river, exact bunching | f32 | 2.25 | 0.36 | 0.58 | 6.2x |
| river, exact bunching | compact | 2.30 | 0.38 | 0.61 | 6.1x |
| river_big, exact bunching | f32 | 9.92 | 1.05 | 1.71 | 9.4x |
| river_big, exact bunching | compact | 9.92 | 1.24 | 1.81 | 8.0x |
| turn, exact bunching | f32 | 46.4 | 5.08 | 8.16 | 9.1x |
| turn, exact bunching | compact | 47.5 | 5.10 | 8.21 | 9.3x |

**Mac M3 Pro**, 11 threads, mean of 2 runs (raw/mac/runs.jsonl). **Noisy**: other builds held the load around 60. That
slows the CPU side in particular, so the GPU's lead is probably overstated.

| spot | storage | CPU | native Metal subtree |
|---|---|---|---|
| river | f32 | 0.078 | 0.088 |
| river | 16-bit | 0.103 | 0.106 |
| river | compact | 0.093 | 0.122 |
| turn | f32 | 19.6 | 3.03 |
| turn | 16-bit | 23.5 | 3.27 |
| turn | compact | 29.2 | 3.24 |

## What `auto` does

No default changes. `theta tune` has 16-bit classes (`chipev-16bit`, `payoffs-16bit`), and `auto` sends a 16-bit solve
to the GPU only for a class measured faster on that machine. No machine has been tuned for them yet, so **`auto` sends no
16-bit class to the GPU today**; `device: "gpu"` does. Which classes
move depends on each machine's CPU as well as its GPU, so the tables above do not predict it: `theta tune` does.

## Pods

Six RTX 4090 pods, all confirmed gone (404), about $1.32: $0.93 billed for five, and $0.39 estimated for the last, which
Runpod had not billed yet (results/gpu_cloud/ledger.tsv).

| pod | theta commit | cost | used for | raw output |
|---|---|---|---|---|
| 1 vxtikf4208i91w | 55fe55d, then 73503bc + 0559e70 | $0.200 | tests; the host's CUDA did not work (cuInit error 999) | raw/pod1_vxtikf_no_cuda, raw/recovered/1_* |
| 2 u186i78mfq7ox5 | none (no code sent) | $0.018 | same broken host, diagnosed and stopped | raw/recovered/2_* |
| 3 vj68kz4r8xwkm4 | d9ac6de, then 273a346 | $0.522 | tests, the error 700 hunt, tests after the fix | raw/pod_rtx4090 (tests), raw/recovered/3_* |
| 4 q9qzwdeg4ij52l | f305578 | $0.171 | the timings above | raw/pod_rtx4090/raw/runs.jsonl, raw/recovered/4_* |
| 5 6mx8b4s8739s8l | 5d03a17 | $0.020 | test of the launcher's one-commit download | raw/recovered/5_* |
| 6 aobx0ruafsz4p7 | a9d870b, then its fixes up to 6ec5acd | $0.386 (estimate) | compile check, goldens, CUDA tests | raw/pod6_aobx_verify, raw/recovered/6_* |

raw/recovered holds what the session printed from each pod, with addresses and local paths removed. It is a record of
commands and (often shortened) output, not the original files.

**Never copied off a pod, or lost afterwards:**

- Pod 3: the full compute-sanitizer logs. The error counts and first errors are in raw/recovered/3_*.
- Pod 3: the logs of the test run before the fix. The panics and per-test exit codes are in raw/recovered/3_*.
- Pod 3: the per-run lines of the timings made with a binary from before the fix. They were copied, then deleted on the
  Mac when the good timings replaced them. The averages are in raw/recovered/3_vj68_timings_before_fix.txt.
- Pods 3 and 4: the machine record (CPU model, thread count, compiler, nvidia-smi). **So the CPU
  model and thread count behind the RTX 4090 table's CPU column are not recorded.**
- Pod 1: the output of its first, interrupted run (before the locks merge), and the setup and build logs of pods 1, 3
  and 4.

No figure in the tables above depends on a lost file. `runpod.sh` now copies results during the run and refuses to
terminate a pod without a verified copy (scripts/gpu-cloud/README.md, "Results are never lost").

Rerun: `scripts/gpu-cloud/storage_session.sh` in a pod. On the Mac: `cargo nextest run --cargo-profile fast-test -p
theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib`, and the `cubecl_bench` example.
