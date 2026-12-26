# Preflop on the GPU: class `preflop.nash` on Metal (2026-12-22)

Part 2 (2026-12-23): the bunching effect on the GPU, classes by tree and algorithm, the density threshold, the
measured picks: `results/preflop_gpu_2026-12-23/README.md`.

Branch `theta-preflop-gpu`. Design and what is still to do: the handoff note `preflop-gpu.md` (2026-12-22).

The enumerated push/fold and raise-tree engine (`nash`, engine `enumerated`) spends about 91 % of a 6-max solve in
each iteration's three-way updates: the three-way showdown tables and the card-removal weights of three players who
all put chips in. Those tasks now run on the GPU in one Metal launch per iteration. Everything else stays on the
CPU, unchanged: the tree walks, fictitious play and CFR+, nodelocks and the checks. The CPU stays the referee:
`device: "cpu"` gives the same bits as before.

## Precision and agreement

The kernel is double-float (pairs of f32, about 48 bits of mantissa), not f32. The engine checks every weight stays
within 1e-12 of [0, 1], and f32 would break that check under CFR+.

| check | spots | result | bar |
|---|---|---|---|
| double-float twin vs the engine's f64 tasks, every task of 3 iterations | 4 spots below | worst 1.3e-13 of the terms' magnitude | `AGREEMENT` 1e-12 |
| Metal vs the twin (Rust, op for op) | chip3, icm4 dead SB | bit for bit | exact |
| whole solves, GPU vs CPU: EV and exploitability, relative to the largest EV (push/fold; CFR+ also on a raise tree) | 4 spots × FP and CFR+, chip3_raise CFR+ | worst EV 4.1e-15, exploitability 5.5e-16; strategies within 5.2e-11 (CFR+), 0 (FP) | `SOLVE_EV_TOLERANCE` 1e-6 |

Measured gaps per spot (`whole_solves_match_the_cpu`, 200 iterations, 60 for 6-handed):

| spot | algorithm | strategy | EV | exploitability |
|---|---|---|---|---|
| chip3_bbante | FP | 0 | 2.2e-16 | 0 |
| chip3_bbante | CFR+ | 0 | 1.7e-15 | 2.2e-16 |
| icm4_ante | FP | 0 | 0 | 0 |
| icm4_ante | CFR+ | 7.2e-12 | 4.1e-15 | 2.2e-16 |
| icm4_dead_sb | FP | 0 | 1.0e-16 | 0 |
| icm4_dead_sb | CFR+ | 5.5e-12 | 4.2e-16 | 1.0e-16 |
| chip6_bbante | FP | 0 | 3.7e-16 | 5.5e-16 |
| chip6_bbante | CFR+ | 5.2e-11 | 5.5e-16 | 1.8e-16 |
| chip3_raise (raise tree) | CFR+ | 1.1e-11 | 3.5e-14 | 5.3e-16 |
| chip3_raise (raise tree) | FP | 0.76 | 4.6e-5 | 8.9e-4 |

`chip3_raise`: 3 × 250k (25bb), opens to 2.2bb or all-in, chip EV, BB ante 1bb posted first, from the stack, 150
iterations (`raise_trees_match_the_cpu`).

### Fictitious play on raise trees: a near tie can split the other way

With CFR+ the GPU follows the CPU to rounding at every length. Fictitious play does too on push/fold trees. On raise
trees, though, its best response can break a near tie the other way once the last bits differ, and from then on the two
runs follow different paths, so the answers after a fixed number of iterations differ by about the
remaining convergence error. Measured on the bench's nash6 spot (`nash_gpu_bench`, `NASH_GPU_BENCH_ITERATIONS`), as the
largest gap of an EV or an exploitability relative to the largest EV:

| iterations | 1 | 3 | 10 | 30 | 100 |
|---|---|---|---|---|---|
| nash6, fictitious play | 0 | 0 | 1.4e-4 | 4.2e-4 | 6.8e-4 |
| nash6, CFR+ | 0 | 5.4e-16 | 2.0e-15 | 3.3e-13 | 4.4e-14 |

So the GPU is **opt-in** (`device: "gpu"` / `"gpu_only"`): `auto` keeps the CPU, and `theta tune` measures
`preflop.nash` and records whether the GPU was faster (`gpu_faster`) but keeps the CPU. A class key covers every tree,
so tune cannot tell a push/fold solve from a raise tree. Ways to lift this are in the handoff note: a tie rule
with a margin, which would change the CPU's answers too, or classes split by tree kind.

Spots (blinds 10k/5k unless said; chips):
- `chip3_bbante`: 3 × 100k, chip EV, BB ante 10k (1bb) posted first, from the stack;
- `icm4_ante`: 150k / 90k / 60k / 120k, ICM 50/30/20, a regular ante of 1,250 each (0.125bb), from the stack;
- `icm4_dead_sb`: 120k / 60k / 30k / 90k, ICM 50/30/20, no small blind (dead SB), regular ante 1,250 each;
- `chip6_bbante`: 6 × 120k, chip EV, BB ante 1bb posted first, from the stack.

## Failures

A failed GPU batch (error, missing results, a late error after the launch) is never used. With `device: "gpu"` the
CPU computes that flush and the rest of the solve, and the answer records `run.gpu_failure`. With `device: "gpu_only"`
the solve stops with `device refused: gpu: the GPU failed at iteration N: ...`. Tested by fault injection
(`a_gpu_failure_falls_back_or_fails_loudly`): a fallback from the first batch is bit-identical to the CPU.

## Speed

`nash_gpu_bench 3` (release, feature `gpu`) ran under `scripts/bench.sh lock --quiet` at 22:00. The machine never got
quiet: the 1-minute load was 64-82 from other agents' builds and tests, so after the 1,500 s cap it timed anyway,
**marked noisy**. Raw output: `raw/nash_gpu_bench.txt`. Method: per spot, one cold GPU solve (shader compile and
the 92 MB table), one warm CPU solve, then 3 CPU and 3 GPU solves interleaved from the same built tree, timing
`Solver::iterate` only. Medians below. Blinds 50/100, BB ante 1bb posted first, from the stack. Push/fold trees
unless named. M3 Pro, 11 CPU cores, 18 GB.

| spot | players | iterations | CPU s | GPU s | GPU speed-up | max EV gap | tasks / iteration | density |
|---|---|---|---|---|---|---|---|---|
| pf3 (10bb, chip EV) | 3 | 2000 | 0.58 | 0.53 | 1.10x | 4.3e-16 | 4.6 | 0.006 |
| pf6 (12bb, chip EV) | 6 | 300 | 1.64 | 1.52 | 1.08x | 3.7e-16 | 71 | 0.002 |
| pf6_icm (12bb, ICM 50/30/20) | 6 | 300 | 1.50 | 1.61 | 0.93x | 0 | 67 | 0.001 |
| nash6 (25bb, 2.2bb / all-in tree, FP) | 6 | 300 | 4.03 | 4.68 | 0.86x | 7.3e-5 (FP near tie) | 167 | 0.019 |
| nash6_cfr (the same, CFR+) | 6 | 300 | 25.2 | 9.0 | **2.80x** | 8.2e-14 | 179 | 0.075 |
| pf9 (12bb, chip EV) | 9 | 300 | 5.71 | 8.57 | 0.67x | 3.7e-16 | 322 | 0.002 |
| pf9_icm (12bb, ICM 9 places) | 9 | 300 | 4.73 | 7.94 | 0.60x | 3.1e-16 | 306 | 0.001 |

Density is the share of the (changed class × present class) pairs out of 169 × 169 per task: how much work each task
gives the GPU.

- **CFR+ on a raise tree is where the GPU pays: 2.8x.** CFR+ changes every class every iteration (density 0.075),
  so each launch has real work.
- **Fictitious play on push/fold trees gives it almost nothing.** Only the few classes whose best response changed
  have work (density 0.001-0.006). A launch then costs about what the CPU spends on the whole flush, so the result is
  break-even at 3-6 players and slower at 9.
- Noisy, as said. The CPU side shared 11 cores with load 64-82 and the GPU side shared the GPU with other agents'
  tests, so take the ratios as rough. Re-run quiet: `scripts/bench.sh lock --quiet -- nash_gpu_bench 3`.
- What follows: the GPU path suits CFR+ (and dense updates in general). The handoff note's kernel ideas (threadgroup
  tiles, splitting the `a` loop over a SIMD group) and a density threshold below which a flush stays on the CPU are
  the next steps. With those, tune could choose per class and algorithm.

## Commands

```
cargo test --profile fast-test -p theta-preflop --features gpu --lib -- nash_gpu --nocapture
cargo test --profile fast-test -p theta-api --features gpu --test preflop_gpu
scripts/bench.sh lock --quiet -- cargo run --release -p theta-preflop --features gpu --example nash_gpu_bench -- 3
```
