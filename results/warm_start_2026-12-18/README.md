# Warm start from a coarse solve (2026-12-18, slot b, branch theta-warm-start)

The second of the three engine items the owner queued after the spike guard (docs/ROADMAP.md, "Next three", item 2):
solve a lighter tree of the same postflop spot first (fewer bet sizes), map its regrets onto the full tree, finish
exactly on the full tree. Goal: 1.5-2x fewer iterations to the same exploitability on GTO Wizard-sized trees; keep it
only if the total time (coarse solve + mapping + full solve) falls. Answers stay exact: the full tree is solved to its
own target and its exploitability is measured exactly on it, as in every solve; only iterations are saved.

**Verdict: the goal is not met and the total time does not fall, so it is not kept as a solve option.** Through
`postflop_solve` on six GTO Wizard spots the warm start took 0.72x to 1.26x the cold solve's wall time (median 1.03x):
0.88x on a 16-bit multi-size flop, 1.23x on a compact one, 0.72-1.26x on GTO Wizard turns. Iterations to the target
moved from 0.65x to 1.25x, and DCFR's own non-monotone convergence moves them as much (a cold solve's clock started at 3
instead of 0 saved 17 % on one turn). Peak memory up to +42 % (the coarse tree beside the full one). The engine part
(theta-postflop `warm`, safe, tested, off: no solve calls it) is merged for the tree edits on the roadmap and later
warm-start experiments; the `postflop_solve` argument that was measured is not merged
(`postflop_solve_warm_start.patch` restores it: `git apply` from the monorepo root).

**Ante structure** (every spot): GTO Wizard's MTTGeneral 40.125 library, 8-max, ante 0.125bb from every player, taken
from the stack (not on top), already in the pot at the root; BTN opens 2.3bb, BB calls; postflop no ante is posted.
Chips: 1bb = 100.

## What was built

- **theta-postflop `warm`** (safe code only): `coarse_sizes` / `coarse_config` (the coarse tree: each bet, raise (every
  raise level) and donk menu cut to its middle size, the all-ins kept; Fast mode's rule, theta-study
  `mode::keep_sizes`), and `transfer(coarse, fine, options)`, which walks the two trees together:
  - fold / check / call map to themselves; a bet or raise to the coarse bet or raise nearest in size (a share of the
    pot, of the pot after the call for a raise, on a log scale), among the coarse sized bets when there are any (else
    the all-in); an all-in to the coarse all-in. Chance nodes match by card. A fine action with no counterpart (no
    coarse bet there, another player to act, a terminal) and its subtree start cold (zero), as in a cold solve.
  - the default (`Method::Regrets`): each fine action takes its coarse action's regrets (all of them: `split: false`;
    `split: true` shares them between the fine actions mapped to one coarse action, and scales the subtree by the
    share where the numbers are weighted by that action's frequency), scaled by `weight` 0.3, no strategy sums
    (`sums: false`: the average starts at zero), and the full tree's DCFR clock starts at 0.3 x the coarse
    iterations. The defaults are the best of the exploration below.
  - `Method::Strategy`: Brown & Sandholm's strategy-based warm start (AAAI 2016): the coarse answer mapped onto the
    full tree, one iteration of the full tree's own kernel at clock 1 (whose discounts are 0, so the regrets become
    the mapped answer's own regrets in the full game), weighted as `equivalent` iterations. Kept for the record and
    the tests: measured worse (below).
  - every storage pair (f32, 16-bit, the low-memory f32 regrets, the compact storage's 8-bit river; through each
    node's own encoding), isomorphic or full trees on either side (a reduced coarse tree is expanded for a full fine
    one: the GPU's case). Invariants checked: the same board, pot, stack, hands and weights, a fresh full tree, rows of
    the decision's shape, finite values.
- **theta-study `spots::warm`, measured and not merged** (`postflop_solve_warm_start.patch`, with its theta-api test,
  the CLI flag, the golden of the CLI's help and the USAGE text; the schema has no `default` because the solve cache and
  spot fingerprints hash the schema's defaults, and `warm_start` joins `NOT_THE_SPOT`): `postflop_solve`'s
  `warm_start` (`true`, or `{"bets", "accuracy"}`): the coarse tree is solved before the full tree is built (so only
  the mapping holds both), to 2 % of the pot (or twice the target when looser), in the storage auto picks within the memory left beside the full tree (a last-iterate full tree gets a
  last-iterate coarse one: the same kernel), on the device auto picks; its progress is reported as the warm start's
  (`warm_start: "coarse"`, never `done`). `run.warm_start` reports the coarse solve and the mapping; `run.iterations`
  counts the full tree's iterations, `run.total_iterations` adds the clock it started at. The CLI: `theta postflop
  solve --warm-start`.
- **Tests** (`crates/theta-postflop/tests/warm_start.rs`, `warm::tests`): the identity transfer keeps the answer in
  every storage (f32 bit for bit; 16-bit within its rounding; 8-bit within its unbiased rounding); new sizes share or
  copy the nearest coarse size's rows exactly as specified and the root starts with the coarse strategy; every
  storage pair and a reduced coarse tree into a full one map and converge; other spots, used games and bad options are
  refused; the strategy-based form converges in f32 and compact; with the `gpu` feature, the GPU continues a warm
  start as the CPU does (f32: within 0.2 % of the pot after 10 and 60 iterations; the low-memory last iterate: the
  same after 10, within 0.5 % after 60, where a cold start's CPU and GPU runs already differ by 0.13 %); and the
  **differential test**: on a turn (to 0.3 %)
  and a river (to 0.1 %) with four bet and two raise sizes, the warm-started and the cold solve both reach the target
  measured exactly on the full tree, their game values agree within the sum of their exploitabilities, and the root's
  frequencies agree within 5 points. A control in the exploration: with the coarse tree equal to the full tree
  (`--coarse same`, weight 1, sums), the warm solve continues the cold one bit for bit (130 + 110 = 240 iterations,
  the same EVs).

## Exploration (engine only, `engine/`)

theta-postflop's `warm_bench` example (`cargo run --release -p theta-postflop --example warm_bench -- SPOT ...`), f32
unless said, exploitability checked every 10 iterations, every core, during the night window (06:59-07:35) on a
shared machine (another agent's processes and the editors, swap at 8.0-8.5 GB and not growing). Iteration counts are
deterministic (the same bits on any thread count); times are indicative. GTO Wizard 40bb BTN vs BB flop ranges
(`results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json`); `turn_gtow` is GTO Wizard's Ks7d2c turn menus
(BB turn 20 / 50 % and all-in, raises 33 / 55 % | 33 / 55 % | all-in; BTN turn 20 / 33 / 55 / 83 / 125 / 200 % and
all-in; river BB 20 %, BTN 50.6 %, raises by level; cap 4, min-raise, all-in threshold 0.65 on the turn) on five
boards (pot 850, 3,650 behind; flop-root ranges after a flop bet and call, an approximation of the line).

- **The first version did not help** (weight 1, split, sums; coarse to 0.6 %): 270 iterations to 0.3 % on Ks7d2c4h
  against 240 cold. The mapped start is 24-30 % of the pot exploitable (cold reaches that in 10 iterations): every new
  size's subtree is a copy of another size's, and a best response exploits the copied responses (a defender folding
  to a 20 % bet as often as to a 55 % one). With weight 1 the fine solve has to unlearn 100 iterations of the coarse
  tree's regrets there.
- **Variants** (`engine/turn_variants.jsonl`, `analyze.sn`; medians over the five turns, warm / cold, the coarse solve
  included in the time):

  | variant | to 0.5 %: iterations, time | to 0.3 % | to 0.2 % |
  |---|---|---|---|
  | split, weight 1, sums, coarse to 0.4 % | 1.79x, 1.81x | 1.38x, 1.41x | 1.52x, 1.53x |
  | split, weight 0.3, sums, coarse to 2 % | 1.07x, 1.10x | 0.89x, 0.97x | 0.95x, 1.03x |
  | **copy, weight 0.3, no sums, coarse to 2 %** | **0.91x, 0.96x** | **0.75x, 0.83x** | **0.80x, 0.87x** |
  | copy, weight 0.3, no sums, coarse to 6 % | 0.91x, 0.93x | 0.75x, 0.81x | 1.00x, 1.05x |
  | copy, weight 1, sums, coarse to 2 % | 1.38x, 1.47x | 1.20x, 1.24x | 1.20x, 1.23x |
  | split, weight 0.3, no sums, coarse to 6 % | 0.93x, 0.97x | 0.90x, 0.93x | 0.92x, 0.94x |
  | copy, weight 0.1, no sums, coarse to 6 % | 1.15x, 1.18x | 1.00x, 0.98x | 1.00x, 0.98x |

  Per board the best variant ranges from 0.62x (QhJhTc2s, 130 vs 210 iterations) to 1.07x (6h5h4cKd).
- **The noise is as large as the gain on turns.** DCFR's exploitability is not monotone (Ks7d2c4h cold: 0.42 % at 150,
  0.50 % at 170, 0.31 % at 230), so iterations to a target move by whole bumps. A cold solve whose clock merely starts
  at 3 instead of 0 needed 200 iterations instead of 240 on Ks7d2c4h. Changing only which raise size the coarse tree
  keeps (Fast mode's rule: the lower middle size; `engine/turn_keep.jsonl`) moved the best variant from 0.83x to 0.95x
  time at 0.3 %; a coarse tree with two sizes per menu: 0.80x iterations, 0.94x time.
- **Strategy-based warm start** (Brown & Sandholm 2016, the roadmap's note): weighted as 5-40 iterations it is far
  worse (280-2,380 iterations to 0.3 % on Ks7d2c4h): DCFR keeps positive regrets almost undiscounted, so T x the
  mapped strategy's large regrets take about T iterations to unlearn. Weighted as 1-3 iterations it equals a cold solve
  (200-230).
- **The flop did better**: the monotone flop Qs8s3s with the BTN's 20 / 33 / 75 / 125 % and all-in, BB's 33 % lead,
  turns and rivers 33 / 66 / 125 % and 33 / 75 / 150 % (raises all-in, cap 3), in 16-bit storage (1.75 GB; f32 needs
  3.4 GB), the coarse tree by Fast mode's rule (flop 33 %, turn 66 %, river 75 %): cold 520 iterations, 235 s to 0.3 %;
  warm 60 coarse iterations (4.6 s, the coarse tree is 0.19x the full tree per iteration) + 360 iterations, 152 s in
  all: **0.69x iterations, 0.65x time** (0.80x / 0.76x to 0.5 %). Peak RSS 1,751 -> 2,071 MB (the coarse tree beside
  the full one while mapping). `engine/flop_mono_16bit.jsonl`.
- **Which size the coarse tree keeps** (`coarse_rule.tsv`, through `postflop_solve`, iterations at each check of the
  default schedule, so in steps of 25-50): Fast mode's rule (the middle size, the lower of two) against the size
  nearest the geometric middle (the larger of a tie; `coarse_geometric.sn` writes it as `warm_start.bets`). On the
  four GTO Wizard turns to 0.2 %: cold 333 / 433 / 283 / 187, Fast mode's rule 233 / 283 / 333 / 233, geometric
  233 / 333 / 283 / 187 (both a median of about 0.9x, inside the schedule's steps). On the flop the geometric rule keeps
  the 75 % flop bet instead of 33 % and is far worse: 683 iterations to 0.3 % against 533 cold and 433 with Fast mode's
  rule. Fast mode's rule is the default.
- **"Edit the tree" (a size added to a solved tree, docs/ROADMAP.md)**: the Ks7d2c4h turn without the BTN's 83 % bet,
  solved to 0.3 % (210 iterations), the 83 % bet added and solved again warm (weight 1, sums): it starts at 3.3 % and
  needs 200 more iterations to 0.3 % (a cold solve 240). DCFR's convergence from a few % of the pot down to 0.3 % takes
  about as long from a nearly solved start as from scratch, so that feature should not expect large savings from a
  warm re-solve on turns either.

## Measurements through `postflop_solve` (CLI)

The integration of the patch, release build (`cargo build --release -p theta-cli`, theta-warm-start on main 27174a1),
`run.sh` (needs the patch: it passes `warm_start`) under `BENCH_ANYTIME=1 scripts/bench.sh lock --quiet` (08:20-09:26,
after the night window; the lock held, a quiet machine at the start: load under 3, no cargo), `THETA_CACHE=off`,
`THETA_TUNE=off` (every core), a no-swap watchdog (none fired; swap 7.7-8.6 GB, moved by other programs: a 1.3 GB node
runtime, a 0.65 GB decompiler, Chrome; free + inactive memory 17-22 %). Each repeat is a fresh process; cold and warm
alternate (which goes first alternates). Default check schedule (every 10 iterations at first, then a quarter of the
iterations done, at most 50), so iteration counts move in steps of up to 50. `spots.sn` writes the requests:

- **Turns**: GTO Wizard's turn roots of four library flops (`turn_requests.json`: turn-root ranges and menus exactly as
  `scripts/compare_gtow.js --turn` builds them; raises by level, min-raise, all-in threshold 0.65), to 0.2 % of the
  pot, f32.
- **Flops**: the 40bb flop ranges on a multi-size menu (BTN 20 / 33 / 75 / 125 % and all-in, BB leads 33 %; turns 33 / 66
  / 125 %, rivers 33 / 75 / 150 %, all-in raises, cap 3), to 0.3 %: Qs8s3s with `memory_mb` 2600 (storage auto: 16bit,
  1,785 MB; f32 would need 3,355 MB) and Th9h6c with `memory_mb` 2000 (auto: compact, 1,213 MB; f32 6,995 MB, 16bit
  3,718 MB). The coarse trees got f32 (Qs8s3s) and low-memory f32 (Th9h6c: the full tree's last iterate, DCFR+).

Medians (`cli/summary.md`, every process in `cli/runs.tsv`, each run's checks and `run.warm_start` in
`cli/checks.json`); Th9h6c has two repeats each (the third was stopped to keep swap from growing; its iteration counts
are the same bits in every repeat):

| spot | storage (coarse) | iterations cold / warm (+ coarse) | to 0.5 / 0.3 / 0.2 %: cold vs warm | wall s cold / warm | warm / cold | peak RSS MB cold / warm |
|---|---|---|---|---|---|---|
| flop Qs8s3s | 16bit (f32) | 533 / 433 (+62) | 333 vs 233 / 533 vs 433 / - | 212.5 / 186.6 | **0.88x** | 1,908 / 1,850 |
| flop Th9h6c | compact (f32 low-memory) | 483 / 583 (+150) | 433 vs 583 / 483 vs 583 / - | 516.1 / 637.1 | **1.23x** | 1,236 / 1,758 |
| turn Ah9d4cJs | f32 (f32) | 187 / 233 (+50) | 120 vs 120 / 150 vs 187 / 187 vs 233 | 2.67 / 3.37 | **1.26x** | 279 / 281 |
| turn Ks7d2c4h | f32 (f32) | 333 / 233 (+50) | 120 vs 120 / 187 vs 187 / 333 vs 233 | 6.76 / 5.16 | **0.76x** | 354 / 356 |
| turn Qs8s3s2d | f32 (f32) | 433 / 283 (+50) | 150 vs 187 / 333 vs 233 / 433 vs 283 | 6.07 / 4.35 | **0.72x** | 292 / 314 |
| turn Th9h6c2d | f32 (f32) | 283 / 333 (+40) | 96 vs 96 / 283 vs 120 / 283 vs 333 | 2.71 / 3.19 | **1.18x** | 237 / 233 |

Median warm / cold wall time over the six spots: **1.03x**. Every warm solve reached its target measured on the full
tree (0.14-0.28 % of the pot against the cold solves' 0.15-0.29 %). The compact flop shows how the last iterate
decides alone: the warm run led until iteration 283 (0.63 % of the pot against 1.22 %), then spiked to 1.51 % while the
cold run dropped from 1.08 % to 0.32 % at 433; one check decides the count. The turns at 0.2 % show the same: Th9h6c2d's
warm run was at 0.3 % at 120 iterations (cold 283) and then needed 333 to reach 0.2 %.

## Why it does not pay, and what would

- A mapped start is a bad strategy for the full game exactly where the trees differ: every new size's subtree is a
  copy of another size's, so the responses are priced for the wrong bet, and the exploitability (a worst case) sees
  that at once (24-30 % of the pot at the start, which a cold DCFR reaches in about 10 iterations). The regrets that
  carry the coarse answer then have to be unlearned there, and DCFR's convergence from a few % of the pot down to
  0.2-0.3 % takes about as long from such a start as from scratch (also from a fully solved tree with one size added:
  200 of 240 iterations).
- What the numbers say would work instead: a start that is good on the new parts too (a net that predicts the
  responses to each size from the price; the ROADMAP's warm-start nets), or skipping the parts that do not change (the
  tree edits: re-solve only below the edited decision).

## Files

- `README.md` (this), `postflop_solve_warm_start.patch` (the measured `postflop_solve` integration).
- `spots.sn`, `run.sh`, `summary.sn`, `turn_requests.json`: the CLI measurement (needs the patch); `cli/`: its data.
- `coarse_geometric.sn`, `coarse_rule.tsv`: the coarse-rule comparison.
- `engine/`: the engine-level exploration (`run_variants.sh`, `analyze.sn`, the jsonl data).
- Code: `crates/theta-postflop/src/warm.rs`, `tests/warm_start.rs`, `examples/warm_bench.rs`.
