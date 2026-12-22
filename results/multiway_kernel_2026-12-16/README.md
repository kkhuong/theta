# 3-way showdown kernel, 2026-12-16

Stream "3-way kernel" (the owner approved 2026-12-16): make theta's 3-player postflop solves faster, mainly the showdown
kernel (`theta_postflop::multiway::showdown`, 87 % of a turn solve's samples in refactor phase 2), inside
ARCHITECTURE.md principle 8. Branch `theta-3way-kernel` (slot a) on main 6f53b7b, rebased on 2081175. Machine: M3 Pro (5 P + 6 E cores),
18 GB, shared with four other agents (load 15-80 most of the evening). Correctness with the `fast-test` profile,
timings with `--release`. **Ante structure** (the spots of `results/multiway_2026-12-14`, inputs in
`results/refactor_phase2_2026-12-16/3way/inputs`): the solver takes the pot at the flop as dead money; it is 9 bb =
3 x 2.5 bb + SB 0.5 dead + **BB ante 1 bb posted on top of the stack** (not from it), 97.5 bb behind each (ICM spots:
the same pot, 21 / 16 / 31 bb behind; river_limp4: a live $1-$3 limped pot of $12, no ante, $297 behind, rake 10 % up to $5); no ante in the postflop tree itself.

## What changed

All in `crates/theta-postflop/src/multiway/showdown.rs`; the kernels before are frozen in `showdown/reference.rs`
(`Terminal::eval_reference`), used only by tests and the benchmark example. The derivations are in the functions'
doc comments and `docs/reference/multiway.md` ("Showdown with three-way card removal").

1. **Chip EV, three players in: `sweep_u`.** The old kernel corrected every hand with an O(52) sparse loop over the
   cards y of rows h1 and h2 (5 cells, 2 gathers and 3 flops each) and recomputed five 52-long dot products per
   strength group. Written with the payoff by non-cumulative class `U[a][c]`, the value needs, per card, each
   opponent's mass by class and the payoff-weighted masses `psi[a][y] = sum_c U[a][c] k_c[y]`,
   `phi[c][y] = sum_a U[a][c] j_a[y]`; one sweep in strength order keeps them up to date (a hand changes class
   at most twice: stronger -> tied -> weaker), and per hand only the opponents' hands that hold h1 or h2 remain
   (about 4 (n_j + n_k) / 47), each one or two loads and an FMA.
2. **Folds and two-way showdowns: `two_way`.** When the traverser's payoff depends on one opponent only (the other
   folded, or the traverser folded under chip EV: a constant payoff; every fold terminal), the third player is only
   card removal: `v(h) = K(h) M - T + sum_{c = {h_i, y}} reach_d(c) (L[y] - ...)`, O(1) plus ~4 n_d / 47 per hand,
   no sweep at all for constant payoffs. These were 78-81 % of the terminal evaluations of the standard spots and
   ran the full three-way sweep before.
3. **ICM / bounties, three players in: `semi`.** The separable part goes through `sweep_u` (the "between" cells of
   the ordered-pair correction folded into its payoff). The four masses of ordered pairs (b > c, b = c; all and both
   weaker than h) come from one merged sweep of the two opponents (`PairSweep`: `K(b)` for j's hands, j's masses by
   card per strength group of k) instead of five (strengths + 1) x 53 prefix tables and a dense 52-card loop per
   hand; the pairs where c touches h are k's hands {h_i, y} only, priced with 3-card inclusion-exclusion from their
   group's row.
4. **Traverser folded, ICM: `folded_showdown`**, the same way (`PairSweep`).
5. **Exact zeros.** Values under 1e-12 of the terminal's scale (largest payoff x the two opponents' total masses;
   the f64 sums' cancellation noise is ~1e-14 of it) are set to exactly 0. Without this, `sweep_u` left +-1e-15
   where every opponent pair is blocked (the old kernel left noise there too, at other hands), regret matching saw a
   sign instead of a tie, and the tiny isomorphism test (4 combo classes per player) drifted apart: |iso on - off|
   0.036 at iteration 3 (old kernel 1.9e-5). With it: 1.9e-5 at 3, 2.8e-3 at 20, as the old kernel
   (`multiway_correctness::isomorphism_same_values`, unchanged tolerance).
6. Small: the opponents list without a heap allocation per terminal, `weights` without one per payoff lookup, two
   players through a short `heads_up` sweep with the old arithmetic (bit-identical).

Sums stay f64 throughout (principle 8: "sums that decide an answer stay f64"); outputs f32 as before.

## Accuracy (principle 8)

**The answers of all ten standard spots are bit-identical to main** (`accuracy.sn`, `compare.sn`: every number but
the timing fields; both rounds of the A/B). The kernels' f64 results differ from the old kernels' in the last bits
(below), which almost never moves the f32 value a terminal returns, and on these spots never did.

| spot | max gain main (chips, % pot; ICM: $) | max gain new | EVs | gains | per-hand EVs | strategies |
|---|---|---|---|---|---|---|
| flop_srp3_small | 5.8359 (64.843 %) | 5.8359 (64.843 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| river_limp4 | 0.0140 (0.117 %) | 0.0140 (0.117 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| river_srp3 | 0.0288 (0.320 %) | 0.0288 (0.320 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| river_srp3_16bit | 0.0235 (0.261 %) | 0.0235 (0.261 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| river_srp3_icm | 0.00297 | 0.00297 | 0 | 0 | 0 | 0 |
| river_srp3_mccfr | 0.1207 (1.342 %) | 0.1207 (1.342 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| river_srp3_pcfr | 0.0504 (0.560 %) | 0.0504 (0.560 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| river_srp3_pko | 0.00853 | 0.00853 | 0 | 0 | 0 | 0 |
| turn_srp3 | 0.1474 (1.638 %) | 0.1474 (1.638 %) | 0 (0 % pot) | 0 (0 % pot) | 0 (0 % pot) | 0 |
| turn_srp3_icm | 0.04505 | 0.04505 | 0 | 0 | 0 | 0 |

Per terminal, against the reference kernels on every terminal of one walk per traverser after 10 iterations
(`examples/multiway_kernel_bench.rs`, f32 outputs): largest difference / largest |value| of the terminal kind
(`kernel.txt`): chip EV 3e-17 to 5e-17 (all kinds but the folded traverser), folded traverser 3.7e-9 (turn_srp3:
one f32 ulp on one value), ICM / PKO 4e-18 to 6.6e-16, ICM two-way showdown 1.6e-8 (one f32 ulp). Values exactly 0 in
one kernel and not the other: 5-87 per walk (of 10^5-10^6 values), below 1e-14 of the terminal's scale on the
other side: the snapping of item 5 (in the dumps of the isomorphism spot, hands with every opponent pair blocked:
the reference +-1e-15, the new kernels exact 0).

Tests: every multiway test passes (`multiway_correctness` 21 incl. the new `kernels_match_reference_wide_ranges`,
`multiway_bunching` 2, `multiway_save` 2, `multiway_variants` 1); the brute-force agreement at every terminal of the
test trees (chip EV with side pots, ICM, PKO, 4-way) holds at its 2e-4 bar and the new check against the reference
kernels at 1e-6 of the largest value (on the brute-force trees and on river_srp3's wide ranges for chip EV, ICM and
PKO); two players bit-identical. Goldens (golden_api with the `postflop_multiway` case, golden_cli,
golden_formats, golden_ranges, theta-pio `golden`): pass, nothing re-recorded. theta-check: river_polar, river_srp,
turn_srp **PASS**, value diff 0.001 / 0.070 / 0.010 % pot, as in phases 1-3 ([gates/theta_check.log](gates/theta_check.log)).
Full suite on the final branch (rebased on main 2081175; `cargo nextest run --profile fast-test --cargo-profile
fast-test --workspace --no-fail-fast`): **1,116 passed, 0 failed, 14 skipped** ([gates/nextest.log](gates/nextest.log)).
(An earlier run on 4d96a62 under load 40-88 had one failure, `report_queue::tests::one_at_a_time_remove_stop_and_estimate`
"the queue did not finish", the heads-up report queue's 30 s wait, known to fail under load, results/gui_merge_2026-12-16;
it passed alone.) Doctests, check-docs and `scripts/slot.sh verify a`: pass. Heads-up engine: not touched (K72r below).

## Speed

### Kernel, per terminal (one thread)

`multiway_kernel_bench SPOT 10 2 10000`: every terminal evaluation of one walk per traverser after 10 iterations
(up to 10,000, evenly sampled), each kernel twice, microseconds per evaluation:

| spot | kind | evaluations | reference us | new us | speed-up |
|---|---|---|---|---|---|
| river_srp3 (chip EV) | fold (one left) | 302 | 21.9 | 6.6 | 3.3x |
| | showdown, all in | 206 | 23.9 | 14.0 | 1.7x |
| | showdown, opponent folded | 342 | 30.8 | 12.2 | 2.5x |
| | showdown, traverser folded | 179 | 13.7 | 4.5 | 3.0x |
| | **all** | 1,029 | 24 ms | 10 ms | **2.5x** |
| river_srp3_icm | fold (one left) | 93 | 28.7 | 8.1 | 3.5x |
| | showdown, all in (`semi`) | 96 | 205.0 | 32.8 | 6.2x |
| | showdown, opponent folded | 124 | 38.9 | 14.7 | 2.7x |
| | showdown, traverser folded (`folded_showdown`) | 60 | 63.9 | 11.1 | 5.8x |
| | **all** | 373 | 31 ms | 6 ms | **4.9x** |
| river_srp3_pko | all (all-in 190 -> 29 us, 6.5x) | 395 | 32 ms | 6 ms | **5.1x** |
| turn_srp3 (chip EV) | fold (one left) | 2,960 | 24.0 | 7.5 | 3.2x |
| | showdown, all in | 1,856 | 27.7 | 16.1 | 1.7x |
| | showdown, opponent folded | 3,472 | 34.5 | 13.8 | 2.5x |
| | showdown, traverser folded | 1,712 | 17.6 | 5.8 | 3.0x |
| | **all** (10,000 of 45,544) | 10,000 | 272 ms | 110 ms | **2.5x** |
| turn_srp3_icm | fold (one left) | 2,670 | 26.9 | 8.5 | 3.2x |
| | showdown, all in (`semi`) | 2,172 | 201.0 | 32.4 | 6.2x |
| | showdown, opponent folded | 3,443 | 38.3 | 14.7 | 2.6x |
| | showdown, traverser folded (`folded_showdown`) | 1,715 | 66.0 | 12.0 | 5.5x |
| | **all** (10,000 of 48,327) | 10,000 | 753 ms | 164 ms | **4.6x** |

river_limp4 (4 players) goes through `four`, which calls the 3-player `fast` per conditioning hand; the example's
reference for 4 players is the solver's own `four`, so its kernel row is not a comparison (its solve below is).

### Solves (A/B against main)

`ab.sh OLD NEW OUT 2` (old, new, old, new; one process per spot, `run.sh` under the benchmark lock;
THETA_CACHE=off THETA_TUNE=off, every core). Medians of the 2 + 2 processes (`pool.sn`).

| spot | n | main wall s | new wall s | time | main CPU s | new CPU s | CPU | main footprint MB | new footprint MB | footprint |
|---|---|---|---|---|---|---|---|---|---|---|
| river_srp3 | 2+2 | 1.14 | 1.34 | +18.5 % | 8.7 | 3.8 | -56.5 % | 12.2 | 12.7 | +4.0 % |
| river_srp3_icm | 2+2 | 1.25 | 0.30 | -75.9 % | 9.8 | 2.5 | -74.3 % | 18.1 | 12.6 | -30.6 % |
| river_srp3_pko | 2+2 | 1.21 | 0.31 | -74.4 % | 9.6 | 2.5 | -73.8 % | 18.1 | 12.5 | -31.2 % |
| river_srp3_16bit | 2+2 | 1.17 | 0.50 | -57.3 % | 10.4 | 4.6 | -55.9 % | 11.9 | 12.5 | +5.3 % |
| river_srp3_pcfr | 2+2 | 1.25 | 0.55 | -55.4 % | 11.1 | 4.9 | -55.5 % | 12.4 | 13.3 | +6.9 % |
| river_srp3_mccfr | 2+2 | 7.15 | 6.87 | -4.0 % | 7.6 | 7.1 | -6.8 % | 11.6 | 11.6 | -0.3 % |
| river_limp4 | 2+2 | 17.59 | 6.87 | -61.0 % | 164.0 | 65.5 | -60.1 % | 11.5 | 12.0 | +3.9 % |
| turn_srp3 | 2+2 | 17.76 | 7.30 | -58.9 % | 178.5 | 72.8 | -59.2 % | 42.6 | 41.8 | -1.8 % |
| turn_srp3_icm | 2+2 | 24.61 | 5.44 | -77.9 % | 228.3 | 53.8 | -76.4 % | 57.5 | 46.8 | -18.5 % |
| flop_srp3_small | 2+2 | 9.38 | 4.19 | -55.4 % | 81.7 | 38.8 | -52.5 % | 527.8 | 528.3 | +0.1 % |

Window 21:10-21:17 under the benchmark lock (load 12-18 from other work; [ab/meta.txt](ab/meta.txt)); raw times in
[ab/](ab/). river_srp3's +18.5 % wall is the first process of the new build's first pass (2.29 s wall for 3.8 CPU s:
macOS checks a freshly copied 110 MB binary on its first launch; 0.40 s in the second round against main's 0.92 /
1.35 s); every other spot is the median of two equal-looking runs. "main" is the build of 6f53b7b (the slot's base):
main moved to 2081175 during the stream, with no change to the 3-player path (`git diff 6f53b7b 2081175` touches no
file of `multiway/`, theta-api's multiway JSON or theta-runtime), and the new build is this branch rebased on
2081175.

**Summary: 3-way solves take 2.1-4.2x less CPU** (chip EV turn 178.5 -> 72.8 CPU s, ICM turn 228.3 -> 53.8, 4-way
river 164 -> 65.5, flop 81.7 -> 38.8, ICM / PKO rivers 9.7 -> 2.5) **and 2.2-4.5x less wall time** on every
full-traversal spot; MCCFR (sampled walks, its own terminal path) is unchanged (-4 % / -7 %). Peak footprint: ICM spots
-18 to -31 % (no prefix tables of (strengths + 1) x 53 doubles per terminal), chip-EV rivers +0.5 to +0.9 MB (+4 to
+7 %, the per-thread scratch of the new kernels: card rows of both opponents, ~110 KB per thread against ~90 KB),
turn and flop equal.

### Heads-up

`scripts/bench.sh run <this branch's release> --only k72r --reps 1` (BENCH_NO_WAIT, inside the same lock window):
fingerprint **3b976c2fcce0e77c**, the same as the phase-0 baseline and phase 3 (answers identical), 116.2 s wall /
1,159 CPU s / 4,650 MB (phase 3: 116.5-120.0 s, 1,148-1,158 CPU s) ([k72r/](k72r/summary.md)). The heads-up engine's
code is not touched by this stream.

## Tried and dropped

- Incremental dot products in the old three-way sweep (the five per-group 52-long dot products kept up to date as
  hands enter the classes): 1.10-1.15x on 3-way showdowns, superseded by `sweep_u` (1.7-1.8x).
- `two_way` by cumulative class (a loop over the 3 classes per touching hand): replaced by payoff-weighted per-card
  masses (one load per touching hand) and the same-combo reach and strength stored with each row entry. Against the
  reference in the same run: two-way showdowns 2.6x before, 2.5x after (no gain); folds 2.9x -> 3.3x. Kept for
  folds and because the code is shorter.
- A GPU (Metal) path: not attempted. A terminal now costs 5-35 us on one core, its work is a strength-ordered sweep
  with data-dependent card rows, and a walk evaluates tens of thousands of them per traverser from many parallel
  subtrees; a Metal kernel would first need the walk to batch terminals across the tree (per river board) into one
  dispatch. Our rule (GPU only where it measurably wins, against a finished CPU path) is for a later stream.
- Vectorising the old O(52) loop (dense SIMD over the 52 cards): the earlier sparse loop had already measured 1.4x
  faster than the dense one (docs/reference/multiway.md, 2026-12-14); the new kernels remove the loop instead.

## Reproduce

    CARGO_TARGET_DIR=... cargo build --release -p theta-cli -p theta-api --bin theta --example multiway_kernel_bench
    results/multiway_kernel_2026-12-16/ab.sh MAIN_THETA NEW_THETA OUT 2
    snake results/multiway_kernel_2026-12-16/accuracy.sn OUT/old/r1 OUT/new/r1
    snake results/multiway_kernel_2026-12-16/pool.sn OUT/old OUT/new
    target/release/examples/multiway_kernel_bench results/refactor_phase2_2026-12-16/3way/inputs/turn_srp3.json 10 2 10000

## Decisions for the owner

1. **Time estimate.** `estimate_only`'s `est_cpu_seconds_per_iteration` (and `est_seconds`) now overstate a
   full-traversal 3-way solve about 2.5x (chip EV) to 4x (ICM / bounties). Recalibrating the constants changes the
   `postflop_multiway` golden (`est_cpu_seconds_per_iteration` is recorded, 0.00096707625): a deliberate re-record.
   Kept as it is for now; say if it should be recalibrated (with the re-record).
2. **The paper's Table 3** (evaluator times, O(52n) / O(100n)) is stale; `docs/paper/NUMBERS.md` has the new numbers
   under §4.2, the .tex is unchanged.
3. **`showdown/reference.rs`** (699 lines, the frozen old kernels) stays as the test oracle (agreement at every
   terminal, the kernel benchmark). Keep it, or drop it after a while and rely on brute force alone?
4. **GPU**: not attempted (above); it would need terminal batching across the tree first.
5. **Scratch footprint**: +0.5-0.9 MB on chip-EV river solves (per-thread card rows); merging the two scratch
   structs would save about a fifth of it. Not done (small, and ICM spots are 18-31 % smaller).
