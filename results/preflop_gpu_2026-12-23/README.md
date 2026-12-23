# Preflop on the GPU, part 2: the bunching effect, classes by tree and algorithm, a density threshold (2026-12-23)

Branch `theta-preflop-gpu-2` (from theta-batch-1222e). Part 1 (the kernel, its precision, the first timings):
`results/preflop_gpu_2026-12-22/README.md`. `auto` is unchanged: it still picks the CPU for every `preflop.nash`
class. Section 4 has the measured picks and the change we propose to the owner.

## 1. The bunching effect on the GPU

**Why the refusal could go.** The refusal from 315c1dc kept the GPU off whenever bunching was on, which is the default
outside HRC's mode. The bunching effect (theta-preflop `bunching`, results/pushfold_bunching_2026-12-22) changes only
**two-way showdowns** with folders: their matchup table and per-class normalisation. The CPU updates those ends during
the tree walk (`End::update_two_way`). They never go through the flush that the GPU computes. The flush holds two kinds
of task:

- three-way showdown tables (`Showdown3`);
- the card-removal weights of three players who all put chips in (`triple`).

Both read the **plain** three-way table on the CPU as well. `Solver::folders_of` gives no folders to a three-way end
or to an end with a triple (section 4 of the bunching README: "three-way showdowns keep the plain table"). So with
bunching on, the kernel's inputs and arithmetic are exactly the CPU's. The kernel never needed the bunched two-way
tables. The brief guessed it would, but two-way showdowns are not on the GPU at all.

**What still refuses.** `Solver::use_gpu`, and `set_bunching` after it, refuse if any flushed end ever reads a bunched
table (`flush_reads_bunched`, `BUNCHED_FLUSH_REFUSAL`). No end does that today. The check is there so that three-way
bunching, if it is added later (the planned separable model, `bunching::single_weights`), cannot reach the kernel
unnoticed. HRC's mode and a missing Metal device are refused as before.

A doc fix: the module comment of `bunching.rs` said three-way showdowns "use the separable part only". The code has
never done that: they keep the plain table. The comment now says so and names the plan.

**Proof** (`cargo test --profile fast-test -p theta-preflop --features gpu --lib -- nash_gpu`, THETA_GPU_TEST=1, this
Mac; log `raw/nash_gpu_tests.txt`; 18 of 18 pass):

| test | what | result | bar |
|---|---|---|---|
| `bunched_flushes_match_the_twin_bit_for_bit` | real flushes of bunched solves (the 6 spots below × FP and CFR+, the first 4 flushes each, 6 tasks per flush sampled): Metal vs the Rust twin | 186 tasks, **bit for bit** | exact |
| same | the twin vs the engine's f64 tasks on those inputs | worst 7.3e-14 of the terms' magnitudes | `AGREEMENT` 1e-12 |
| `bunched_whole_solves_match_the_cpu` | whole bunched solves, GPU (every flush) vs CPU | worst EV 6.5e-16, exploitability 3.7e-16 (relative to the largest EV); FP strategies identical to the bit | `SOLVE_EV_TOLERANCE` 1e-6 |
| `bunching_is_no_refusal` | every spot: bunched two-way ends exist, no flushed end is bunched, `use_gpu` accepts, class key `/folded/` | pass | |

Whole bunched solves, GPU vs CPU (strategy: largest gap of any action's frequency; EV and exploitability relative to
the largest |EV|):

| spot | players | payoff | ante | iterations | algorithm | strategy | EV | exploitability |
|---|---|---|---|---|---|---|---|---|
| chip3_bbante | 3 | chip EV | BB ante 1bb, posted first, from the stack | 200 | FP | 0 | 0 | 0 |
| | | | | | CFR+ | 0 | 6.5e-16 | 0 |
| icm3_ante | 3 | ICM 50/30/20 | regular 0.125bb each, from the stack | 200 | FP | 0 | 0 | 0 |
| | | | | | CFR+ | 1.7e-13 | 1.8e-16 | 0 |
| chip6_bbante | 6 | chip EV | BB ante 1bb, first, from the stack | 40 | FP | 0 | 1.8e-16 | 1.8e-16 |
| | | | | | CFR+ | 4.8e-12 | 3.7e-16 | 3.7e-16 |
| icm6_noante | 6 | ICM 50/30/20 | none | 40 | FP | 0 | 0 | 7.6e-17 |
| | | | | | CFR+ | 1.7e-11 | 4.6e-16 | 1.5e-16 |
| chip9_ante | 9 | chip EV | regular 0.125bb each, from the stack | 20 | FP | 0 | 0 | 3.7e-16 |
| | | | | | CFR+ | 2.7e-15 | 1.9e-16 | 1.9e-16 |
| icm9_bbante | 9 | ICM 50/30/20/10/5 | BB ante 1bb, first, from the stack | 20 | FP | 0 | 9.9e-17 | 9.9e-17 |
| | | | | | CFR+ | 1.1e-16 | 2.0e-16 | 2.0e-16 |

Blinds 5k/10k (chips). Stacks: chip3 3 × 100k; icm3 150k/90k/60k; chip6 6 × 120k; icm6 150k/90k/60k/120k/80k/100k;
chip9 9 × 120k; icm9 150k/90k/60k/120k/80k/100k/130k/70k/110k. All push/fold trees, theta's own mode
(`Compat::Fixed`), bunching `folded`, max 3 players in a pot. Part 1's unbunched tests still pass with the same
numbers, including the raise tree (CFR+ EV 3.5e-14; FP 4.6e-5, the known near tie).

## 2. Classes by tree and algorithm

The class key now has the algorithm and the tree as extras, and the real bunching value:

`preflop.nash/<players>/preflop/<size>/<chipev|icm>/<none|folded>/f32+alg=<fp|cfrplus>+tree=<pushfold|raise>`

(`+` separates extras, so CFR+ is `cfrplus`.) `Solver::gpu_class()` builds it from the solve. `tree=pushfold` means
`TreeRules::PushFold`. Any other rules count as `raise`, including a raise tree whose sizes all end up all-in. That
errs on the safe side.

`nash_gpu::exact(tree, algorithm)` decides where the GPU gives the CPU's answer:

- CFR+ on any tree: there is no best response, so there is no tie to break;
- fictitious play on push/fold trees: strategies are identical to the bit in every test above and in part 1.

Fictitious play on a raise tree is not exact. `nash_gpu::decide(.., exact)` keeps `auto` on the CPU for it even if a
tuning file says `gpu`, with the note `NOT_EXACT`. An explicit `device: "gpu"` / `"gpu_only"` still opts in, as
before. Test: `auto_keeps_inexact_classes_on_the_cpu` (a tuning override saying `gpu` for both raise classes: auto
gives the CPU for FP and the GPU for CFR+). `theta tune` measures only exact classes. It records the FP raise-tree
class as "not measured" with the reason.

`theta tune`'s spots:

- default profile: 6-max chip EV push/fold FP 12bb, 6-handed ICM push/fold FP 12bb, and 6-max chip EV 25bb
  2.2bb / all-in by CFR+ (40 iterations);
- `--thorough` adds 3-handed chip EV push/fold FP, 9-handed ICM push/fold FP, and 6-max push/fold CFR+.

Every spot has a BB ante of 1bb posted first, from the stack, and bunching as the default has it (`folded`). The detail
records `would_choose` (the measured pick), `gpu_faster`, `agrees`, the flush counts (GPU / CPU-sparse) and the
threshold. The device table still writes `cpu` for every class: `AUTO_MAY_CHOOSE_GPU = false` in
`theta-api/src/tune/preflop.rs`. Flipping it is the owner's call (section 4).

## 3. The density threshold

DENSITY_PLACEHOLDER

## 4. Measured picks and the proposal for the owner

PICKS_PLACEHOLDER

## Commands

```
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- nash_gpu --nocapture
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-api --features gpu --lib -- tune::preflop nash::
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-api --features gpu --test preflop_gpu --test device --test device_tuned
NASH_GPU_BENCH_MIN_WORK=0,2000,5000,10000,20000,50000,100000,300000 \
  cargo run --profile fast-test -p theta-preflop --features gpu --example nash_gpu_bench -- 3 pf3,pf6,pf6_icm,pf9,pf9_icm
```
