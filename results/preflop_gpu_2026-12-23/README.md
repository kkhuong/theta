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
Mac; log `raw/nash_gpu_tests.txt`, 18 of 18 pass; after the density threshold and the totals fix: `raw/tests_final.txt`, 24 of 24 with `outweigh_tests` (now in `nash::bunching_tests`) and `bunching`):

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
threshold. When this was written the device table still got `cpu` for every class (`AUTO_MAY_CHOOSE_GPU = false` in
`theta-api/src/tune/preflop.rs`); it is `true` since (section 4).

## 3. The density threshold

**The rule.** A flush goes to the GPU only when it is dense enough:

`ops >= GPU_MIN_WORK + GPU_WORK_PER_TASK × tasks`, with `GPU_MIN_WORK` = 16,000 and `GPU_WORK_PER_TASK` = 360.

`ops` (`nash_gpu::flush_ops`) is the flush's multiply-adds per class `x`. A table task gives 13 per (changed, present)
class pair; a triple task gives 2 per (changed class, any class) pair. Sparser flushes run on the CPU, and the solve
counts them (`GpuFlush::cpu_flushes`). `Solver::set_gpu_min_work(m)` changes the threshold per solve: 0 sends every
flush to the GPU, and `u64::MAX` sends none. The work is counted from the tasks before anything is packed, so a flush
that stays on the CPU costs nothing extra. Test `sparse_flushes_stay_on_the_cpu`:

- with a threshold above every flush, the solve is the CPU's, bit for bit, and every flush is counted;
- at the default, EVs stay within the bar.

**Why a rule with a per-task term.** We timed single flushes by shape (`flush_cost_by_work`, an ignored test in
`nash/gpu.rs`; `raw/flush_cost_by_work.tsv`, where `work` is pairs and ops = 13 × work for tables, 2 × work for
triples). There were 60 shapes: table and triple tasks, 1 to 320 tasks, 1 to 169 changed classes against 20 to 169
present ones. Each figure is the fastest of 15 runs. CPU means `run_tasks` on the Nash workload's threads; GPU means
pack, launch, wait and unpack. A least-squares fit, weighted by relative error, gives:

| | fixed | per task | per op |
|---|---|---|---|
| GPU | 239 us | 3.7 us | 0.0062 us |
| CPU | 90 us | 0.32 us | 0.0155 us |

The GPU wins once its lower cost per op pays for its fixed and per-task costs. It launches one thread per task and
class, whatever the work, which is where the per-task term comes from. That break-even is the rule above. It sorts 55
of the 60 shapes the right way. Three of the 5 misses are within 6 % of break-even. The other two are:

- 320 table tasks with 1 changed class against 80 present: the GPU is 2.2× slower, but the rule says GPU;
- one or 8 fully dense triple tasks: the GPU is 1.3-1.8× slower, because 169 threads run long sequential sums.

Neither shape shows up much in real flushes. Fictitious play's flushes have many tasks and few changed classes, and
they mostly fall under the threshold anyway. CFR+ flushes are dense tables. A work-only threshold would not do:

- 320 tasks × 1 × 80 (25,600 pairs) is 2.2× slower on the GPU;
- 8 tasks × 2 × 169 (2,704 pairs) is 2× faster.

**Whole solves** (the density sweep: `nash_gpu_bench` with `NASH_GPU_BENCH_MIN_WORK`). This sweep ran before the
per-task term, with a work-only threshold in pairs. Raw: `raw/sweep_pushfold_fp.tsv` and `raw/sweep_cfr_and_raise.tsv`.
Bunching on; 3 rounds, rotating order; medians. All timings are **noisy**: the machine's load was 45-70 from other
agents throughout, and the fast-test profile was used, not release (same code, no LTO, debug assertions on).

| spot | iterations | CPU s | GPU, every flush | best threshold seen | flush work on the GPU (pairs, mean) |
|---|---|---|---|---|---|
| pf3 (3-handed 10bb, FP) | 2000 | 0.86 | 0.59× | CPU (no flush above 5,000) | 1,177 |
| pf6 (6-max 12bb, FP) | 300 | 5.57 | 0.91× | about 1.0× at 10,000 | 3,560 |
| pf6_icm (FP) | 300 | 5.50 | 0.95× | about 1.0× | 2,772 |
| pf9 (9-max 12bb, FP) | 300 | 13.56 | 0.97× | about 1.0× | 13,228 |
| pf9_icm (FP) | 300 | 13.57 | 0.83× | 1.0× at 20,000 and above (all CPU) | 9,850 |
| pf6_cfr (6-max 12bb, CFR+) | 60 | 1.92 | **1.30×** | every flush on the GPU; 20,000 pairs already loses 0.12× | 26,038 |
| nash6_cfr (6-max 25bb 2.2bb / all-in, CFR+) | 60 | 11.4 | **2.45×** | 2.5-2.8× at any threshold up to 100,000 | 630,515 |
| nash6 (the same, FP; not exact, opt-in only) | 60 | 1.64 | 1.06× | noise | 115,524 |

What this shows:

- **Fictitious play on push/fold gains nothing from the GPU.** With the bunching effect on, a solve spends most of its
  time outside the flush: the folders' tables and the two-way updates. pf6 takes 5.6 s with bunching, against 1.6 s
  without in part 1. Its flushes are also sparse: only the classes whose best response changed. Sending every flush
  to the GPU costs 3-17 %; with the threshold it ties the CPU.
- **CFR+ gains:** 1.3× on 6-max push/fold and 2.5-2.8× on the raise tree. CFR+ changes every class every iteration.
  In pf6_cfr, flushes of 5,000-20,000 pairs still paid on the GPU. So a work-only threshold of 20,000 pairs was too
  high, which is why the rule above is about 16,000 ops (about 1,200 table pairs) plus 360 ops (about 28 pairs) per
  task.

## 4. Measured picks and the proposal for the owner

These are the classes `theta tune` measures, timed with `nash_gpu_bench` at the default density threshold and with
bunching on. Iterations: 100 for push/fold, as tune runs them; 60 for the raise tree (tune: 40). Each class had 3 CPU
and 3 GPU solves, interleaved; we report medians. The pick uses tune's rule: the GPU must win by at least
max(5 %, twice the noise) and agree within `SOLVE_EV_TOLERANCE`. Raw: `raw/picks_pushfold_100it.txt` and
`raw/picks_raise_60it.txt`. All timings are **noisy** (load 45-70, fast-test profile).

| class (players, payoff, tree, algorithm) | CPU s | GPU s | GPU speed-up | margin needed | EV gap | measured pick |
|---|---|---|---|---|---|---|
| 3, chip EV, push/fold, FP (pf3, 10bb) | 0.473 | 0.464 | 1.02× | 5.6 % | 0 | **CPU** |
| 6, chip EV, push/fold, FP (pf6, 12bb) | 2.219 | 2.030 | 1.09× | 6.4 % | 1.8e-16 | GPU (marginal) |
| 6, ICM, push/fold, FP (pf6_icm) | 2.051 | 1.945 | 1.05× | 5.0 % | 2.1e-16 | GPU (marginal: 5.2 % against 5.0 %) |
| 9, ICM, push/fold, FP (pf9_icm) | 4.498 | 4.885 | 0.92× | | 0 | **CPU** |
| 6, chip EV, push/fold, CFR+ (pf6_cfr) | 2.559 | 2.070 | **1.24×** | 5.0 % | 1.8e-16 | **GPU** |
| 6, chip EV, raise 2.2bb / all-in, CFR+ (nash6_cfr, 25bb) | 9.194 | 4.325 | **2.13×** | 28.8 % (noisy CPU runs) | 3.4e-13 | **GPU** |
| 6, chip EV, raise tree, FP (nash6) | 1.232 | 1.323 | 0.93× | | 9.0e-5 | CPU: not exact, never measured by tune |

The sweeps above agree. CFR+ gains 1.2-1.3× on push/fold and 2.1-2.8× on raise trees. Fictitious play on push/fold
is a tie within the noise: 0.83-1.09× across the runs here. That is harmless either way, because its answers are the
CPU's to the bit.

**Proposal for the owner: approved 2026-12-23, applied on theta-preflop-autogpu.** Set `AUTO_MAY_CHOOSE_GPU = true` in `theta-api/src/tune/preflop.rs`.
`theta tune` would then write the measured pick into the device table for the exact classes it measured. On this Mac
that means:

- the GPU for CFR+ classes (any tree);
- the CPU for 3- and 9-handed fictitious-play push/fold;
- either side for the 6-handed fictitious-play push/fold classes. They sit at the margin, and the pick depends on the
  run.

What stays the same:

- fictitious play on raise trees stays on the CPU under `auto` whatever the file says (`NOT_EXACT`);
- classes not measured fall back to `preflop.nash/*` = CPU;
- a machine with no tuning file stays on the CPU.

So the change only matters after a calibration. It would move the default algorithm's push/fold solves (FP) by noise
at most, and speed up CFR+ solves by 1.2-2.8×.

A stricter variant: take the GPU only for `alg=cfrplus` classes and keep the CPU for fictitious play until a quiet
measurement shows a clear win. Either way, re-time quietly first
(`scripts/bench.sh lock --quiet -- nash_gpu_bench 5 pf6,pf6_icm,pf6_cfr,nash6_cfr` in release).

**Found on the way, and fixed** (commit "theta: bunching: a hand's totals ... allow the bunching effect's loose
excess"). With bunching on, `Solver::ev` and `exploitability` kept HRC's strict 1e-5 check on the hand's total
weight, while the per-class check had been loosened for bunching. Measured case: 6-max 25bb, 2.2bb / all-in, CFR+,
BB ante 1bb posted first, chip EV. After 40 iterations, `ev` failed on the CPU with "children outweigh the node:
0.026295 > 0.025973". An API `nash` call there, or tune's raise-tree spot at 40 iterations, would have stopped with
that error. Test `bunching_tests::bunched_totals_allow_the_loose_excess` fails with the old check and passes with
the fix. Numbers are unchanged wherever the old check passed, and solves without bunching keep the strict check.

## After the merge with main (2026-12-23): raise trees with the bunching effect are refused

Main counts a third player who put chips in and folded as a folder of the two-way showdown that follows
(`Solver::folders_of`), so such ends are bunched. They also have flushed three-way updates (`triple`), and the kernel's
agreement with the CPU was measured before those ends were bunched. `Solver::gpu_refusal` refuses a hand with one, inside
the device decision: `gpu` and a tuned `auto` run on the CPU with the reason, `gpu_only` is an error.
The 2.2bb / all-in raise trees above have such ends (3-handed already), so with the default bunching (`folded`)
**the raise-tree gains above (2.1-2.8×) are out of reach for now**, and `theta tune` writes the CPU for that class with
"not measured". `bunching: none` and push/fold trees are as before. It is a precaution, not a measured
disagreement: the flushed part reads the plain three-way table on both paths. To lift it, run on a Mac the bunched
whole-solve tests of `nash_gpu` on a raise tree with the refusal off and compare with the CPU within `SOLVE_EV_TOLERANCE`.
Tests: `bunched_ends_with_three_way_updates_are_refused_by_the_decision`, `spots_are_what_the_notes_say`.

## Commands

```
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- nash_gpu --nocapture
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-api --features gpu --lib -- tune::preflop nash::
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-api --features gpu --test preflop_gpu --test device --test device_tuned
NASH_GPU_BENCH_MIN_WORK=0,2000,5000,10000,20000,50000,100000,300000 \
  cargo run --profile fast-test -p theta-preflop --features gpu --example nash_gpu_bench -- 3 pf3,pf6,pf6_icm,pf9,pf9_icm
NASH_GPU_BENCH_ITERATIONS=60 NASH_GPU_BENCH_MIN_WORK=0,20000,50000,100000,300000 \
  cargo run --profile fast-test -p theta-preflop --features gpu --example nash_gpu_bench -- 3 nash6_cfr,pf6_cfr,nash6
NASH_GPU_BENCH_ITERATIONS=100 cargo run --profile fast-test -p theta-preflop --features gpu --example nash_gpu_bench -- 3 pf3,pf6,pf6_icm,pf9_icm,pf6_cfr
NASH_GPU_BENCH_ITERATIONS=60 cargo run --profile fast-test -p theta-preflop --features gpu --example nash_gpu_bench -- 3 nash6_cfr,nash6
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- flush_cost_by_work --ignored --nocapture
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- bunching_tests
```

Every timing went through `gate.sh`, without the quiet lock, because the trains held the machine. The answer checks
(bit for bit, EV gaps) do not depend on load.
