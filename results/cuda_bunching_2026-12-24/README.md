# Exact bunching on CUDA against the CPU (2026-12-24)

Branch `theta-cuda-bunching-low-memory`. The question: `gpu_cubecl_cuda_bunching_matches_the_cpu_kernel` fails on NVIDIA cards
(Ks7d2c5h, low_memory, iteration 10: exploitability 8.93487 against the CPU's 9.25983 % of the pot, bar 0.01), on main too. Wrong
answer, or another path?

**Another path. The CUDA kernel is right; the test compared something rounding decides.** No solver code changed.

Spot: the test's (pot 100, stacks 150, 14 hand classes for both, bets 50 % and all-in, raise 100 %, two folded players). **Ante
structure**: none, postflop with the dead money in the pot. Machine: RTX 2000 Ada, driver 595.112.13, EPYC 7443P; Vulkan is lavapipe.

## What happens

1. CubeCL's CUDA compiler fuses `a * b + c` into one rounding (`cubecl-llvm`, `fma_contraction`). The CPU and lavapipe round twice (Metal: not looked at).
2. In this spot some actions are worth **exactly** the same. After a check and a 50 % bet some of OOP's hands have a Call regret of
   exactly 0 at iteration 2 on the CPU; on CUDA 0.0004 is left, beside 287 for the all-in. For other hands it is the other way
   round, 0 on CUDA and 0.0001 left on the CPU (`raw/dump_fma.txt`).
3. Regret matching makes that a call about once in a million. The nodes behind the call are then reached: on the CPU nobody arrives
   there and the hands keep mixing evenly, on CUDA they learn an answer to that one hand in a million (285 rows at iteration 2).
4. Two iterations later the hand really calls, against opponents that already play otherwise, and the paths part for good.

## The evidence

- **The cause**: the same kernel with that fusing switched off (one line of `cubecl-llvm`, nothing else) passes the old test, and no
  row of 77,600 (decision, hand) is 1 % apart through iteration 10. With it, 285 rows at iteration 2, 6,741 at 8.
- **One iteration from the same state**, regrets row by row: CUDA is at most 1.3e-6 of the largest regret from the CPU, Vulkan 1.6e-6.
- **The true exploitability** (the CPU's best response to each answer), % of the pot:

  | low_memory, iteration | CPU | CPU, input moved by f32 steps (12 runs) | CUDA | Vulkan |
  |---|---|---|---|---|
  | 10 | 9.260 | 9.260-9.260 | 8.935 | 9.259 |
  | 40 | 1.104 | 1.088-2.546 | 1.859 | 1.467 |
  | 80 | 0.771 | 0.243-0.879 | 0.379 | 0.412 |
  | 160 | 0.132 | 0.091-0.198 | 0.123 | 0.126 |
  | 320 | 0.051 | 0.042-0.064 | 0.051 | 0.053 |
  | 640 | 0.025 | 0.019-0.032 | 0.024 | 0.022 |

- **f32 with sums**: CUDA is at or beside the CPU's range all along (0.00424 against 0.0041 to 0.0047 at 640).
- **Compact**: the same, with spikes on every device: at 640 CUDA read 0.138, and 24 moved CPU runs reach 0.13 to 0.18 between
  iterations 480 and 800.
- **Not special to bunching**: without it, the CPU alone gives 8.57 to 9.12 at iteration 10 when its weights move by up to three f32
  steps. Exact bunching happens to need more than that to tip, which is why the old bar held on the CPU and Vulkan.
- **Marginal and separable bunching** run on the CPU only (the GPU refuses them); the CPU's spread there is of the same kind.
- **Suit twins** (`theta-bunching-suit-twins`) are not involved: that changes weights with more than three folded players; here two.

## The test now

- `steps_agree` (new): both solvers take one iteration from the CPU's own state after 0, 1, 2, 4, 9 and 39 iterations; every regret within
  1e-5 of the largest. River and turn, f32 and low_memory. Ties cannot build up, and errors show: losing showdowns made 0.01 %
  dearer in the kernel fail it at the first iteration.
- **Removed**: the turn's low_memory comparison at iteration 10 (0.01 on exploitability, 0.05 on hand EVs). In its place the solves are
  compared at 320 iterations, both under 0.12 % of the pot, with the suite's usual bars for values and hand EVs. Those are looser than the
  old numbers; the strictness is now in `steps_agree`. A reviewer should judge that trade.
- On the RTX 2000 Ada: passes 3 of 3, and the 23 CubeCL CUDA, lock, unreached and fault tests pass (`raw/tests_cuda_all.txt`).

## Not checked

Native Metal's own bunching test keeps its old
form; the other tests that compare a turn's last iterate at a fixed iteration may hold for the same accidental reason.

## Reproduce

`scripts/gpu-cloud/cuda_bunching_session.sh` in a pod (its second half builds with the fusing off); the ignored tests `bunching_trace_cuda` and
`bunching_trace_wgsl` (`BUN`, `STORAGES`, `AT`, `NUDGES`, `FROM`, `DUMP`). Cost: $0.064 of Runpod (16 minutes at $0.24/h, ledger estimate).

## Review (2026-12-24, independent: the reviewer of `theta-gpu-speed-1224`; commit 43027ea9)

- **Is the cause shown?** Yes. One change (no fused multiply-add, same card, same code) moves iteration 10 from 8.935 to 9.259 against the
  CPU's 9.260 and the old test passes; from one state both devices agree to 1.3e-6 with the fusing on.
- **Does the new test lose anything?** No, it catches more. Weight errors only the GPU sees, on the turn's tree (software Vulkan):

  | planted error | old test | new test |
  |---|---|---|
  | none | passes | passes |
  | every weight 0.01 % off | passes | **fails** |
  | one river card's weights 1 %, 0.1 % off | fails, fails | **fails, fails** |
  | one opponent hand on one river 10 %, 1 % off | fails, passes | **fails, fails** |
  | one pair of hands on one river 50 %, 10 %, 1 % off | passes, passes, passes | **fails, fails, fails** |

  The smallest of these are 6.5e-5 of the largest regret, six times the bar; the healthy kernels stay under 1.6e-6.
- **Added**: `steps_agree` takes a new solver for every step, so what one solver carries between iterations was held only by the looser whole
  solves. Five iterations of one solver must now be five solvers of one iteration each, bit for bit.
- **Corrected**: the tie does not always favour CUDA ("What happens", 2).
- **Together with `theta-gpu-speed-1224`** (70ddbf3a): merges without conflicts and builds; software Vulkan passes.
- **RTX 4090** (driver 595.112.13; 45dd4f7b merged with `theta-gpu-speed-1224` 9fd15043e, main 6b9cdc1f1 included): the test passes, every step
  within 7.6e-7 of the largest regret on the turn's low_memory, the solves at 320 iterations 0.05075 % (CPU) and 0.05091 % (CUDA) of the
  pot: the figures of the RTX 2000 Ada run. All 52 CUDA tests of that merge pass (log: `raw/pod6_review_rtx4090/raw/tests_cuda.txt` in
  `results/gpu_speed_2026-12-24` on that branch).

**Verdict: READY** (45dd4f7b, which adds only tests and text to main's code; this section is the one change after it).
