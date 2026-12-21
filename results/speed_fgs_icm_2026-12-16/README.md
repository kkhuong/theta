# Speed experiments: FGS, enumerated preflop, DE-ICM (2026-12-16)

Three speed experiments Kevin approved, plus the benchmark tooling they needed. They are judged by
ARCHITECTURE.md principle 8 (the accuracy contract), including its iterative-solver bar, which Kevin added
during this work (main 1401307). Branch `theta-speed-fgs-icm` (slot b), rebased on main 1401307.

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS 26.5, shared with two other agents' builds (load 10-100, swap in
use). Every timing below was taken by `scripts/bench.sh ab` (or by hand, `exp3_direct.txt`) in a window the
coordinator reserved (main lock held for slot b, the other slots idle). bench.sh's own quiet check was satisfied
(load under 3, no rustc), and base and new alternated case by case, repeat by repeat. Release builds (fat LTO):
- base (`.theta-target-b/base-bin`): main's theta code plus the tooling commit;
- `exp1-bin`: base plus `exp1_sum_order.patch`;
- `exp3-bin`: base plus the DE-ICM commit.

Runner: `ab_b.sh exp1|exp3`.

**Ante structure** of every preflop case: BB ante of 1bb posted first, from the stack (`bb_ante_first` /
`BigBlindAnteFirst`), no other ante. Blinds 1000/2000 for the FGS and MTT cases, 50/100 for nash6 (25bb, 6-max).

| Experiment | Verdict | Speed (medians, base -> new) | Error vs the reference | Bar |
|---|---|---|---|---|
| 0. `bench.sh compare --tol`, `bench.sh ab`, `fgs_bench` dumps | kept | - | - | - |
| 1. Free summation order (FGS, enumerated) | **dropped**: under the ~20 % speed bar | FGS depth 2-3 -3 to -8 % (one +3.7 %), depth 1 -5 to -17 % (sub-second runs), nash6 -2.5 %, conc_nash6_4 -6.6 % | FGS end equities 1.4e-14; nash6 EVs 3.4e-10 relative; whole FP solves: strategies flip at classes, EVs up to 1.9e-4 relative | ~20 % speed-up (iterative-solver bar) |
| 2. FGS thresholds by bracketed search | **dropped**: fails the threshold bar | not built (3.3-4.9x fewer evaluations measured) | a different threshold in 5-30 % of searches, value gaps up to 0.072 | equal unless the EVs are within 1e-9 |
| 3. DE-ICM window from the stack ratio | **kept** | mtt1000 0.180 -> 0.120 s (-33 %), mtt150 0.070 -> 0.060 s; DE-ICM alone 2.1-2.3x | identical to the last bit (every case and benchmark) | 1e-12 of the prize pool |

## 0. Benchmark tooling (kept)

- `scripts/bench.sh compare --tol BASE NEW` compares the first repeat's outputs (each side's `raw/`) number by
  number within principle 8's bars, and prints each case's largest error per kind; `ANSWER` marks a number outside
  its bar. The bars:
  - preflop EVs: 1e-9 relative. Exploitability, a difference of EVs, is judged against the result's EVs;
  - strategies: 1e-6;
  - range texts: one unit of their last printed digit;
  - FGS end equities: 5e-5;
  - DE-ICM / MTT end equities: 1e-12 of the prize pool;
  - postflop: exploitability no worse, strategies and hand EVs within 1e-3.

  Exact mode (fingerprints) stays the default, for refactor moves.
- `scripts/bench.sh ab BASE_BIN NEW_BIN OUT [--reps N] [--only ...]` runs each case on both builds, alternating
  (which side goes first alternates), under one lock. It writes `OUT/base` and `OUT/new`, then prints the `--tol`
  comparison. A side needs only the programs its cases run.
- `fgs_bench` writes every end equity with `FGS_BENCH_DUMP=FILE`; bench.sh keeps them as `raw/CASE.1.dump`. They
  are gzipped here to keep the folder small.
- Documented in docs/agents.md §9.

## 1. Free summation order (dropped, gain logged)

What was tried (`exp1_sum_order.patch`, applies to main 1401307). Outside HRC mode (`theta_preflop::sums::exact()`:
HRC mode or `THETA_SUMS=exact` keep HRC's order):
- the enumerated engine's `triple_changes`: pairs four at a time, four accumulators per running sum, fused
  multiply-adds (aarch64 only, so portable and CPU-tuned x86 builds keep the same bits), no reach test;
- `table_rows`: fused multiply-adds;
- FGS's threshold solver: `three_way_sum` with four accumulators, one division less per overcaller, and the
  chains' `acc` by fused multiply-adds.

HRC mode stayed on the old code paths (the HRC-mode tests and fixtures passed bit-exact).

**Speed** (`exp1_ab/`, 5 repeats, wall-clock medians; CPU in brackets):

| case | base s | new s | change |
|---|---|---|---|
| fgs_ft6_1 | 0.070 (0.39) | 0.060 (0.36) | -14 % |
| fgs_ft9_1 | 0.480 (4.14) | 0.430 (3.84) | -10 % |
| fgs_ft8nl_1 | 0.210 (1.91) | 0.200 (1.81) | -5 % |
| fgs_ft6ko_1 | 0.060 (0.36) | 0.050 (0.34) | -17 % |
| fgs_ft6_2 | 0.620 (5.45) | 0.530 (5.07) | -15 % |
| fgs_ft9_2 | 16.75 (162.1) | 15.42 (150.6) | -8 % |
| fgs_ft8nl_2 | 6.40 (60.3) | 5.88 (56.2) | -8 % |
| fgs_ft6ko_2 | 0.660 (5.88) | 0.640 (5.61) | -3 % |
| fgs_ft6_3 | 9.84 (97.6) | 10.20 (93.6) | +3.7 % wall, -4 % CPU |
| nash6 | 1.57 (9.07) | 1.53 (8.52) | -2.5 % |
| conc_nash6_4 | 4.28 (30.0) | 3.99 (27.6) | -6.6 % |

The depth-1 cases are mostly process start and table load at 10 ms resolution. On the solves that matter (FGS
depth 2-3, enumerated nash) the gain is 3-8 %. That is far under the ~20 % that principle 8 asks before accepting
changed goldens and FP-band answers, so the code was reverted.

Why so little: the profile (`sample` on ft6 depth 3, base) puts about 40 % in `fast_after_call`. There the
out-of-order core already overlaps the 13-term chains of different overcallers. The remaining cost is table-row
loads from the 92 MB range table and the sequential `acc` recurrence. In nash6 the table tasks are load-bound too.

**Accuracy**, measured anyway (`exp1_accuracy.txt` and the test `fixed_sums.rs` in the patch: old order
vs new, fixed mode):
- FGS end equities: 7e-15 to 1.4e-14 (bench dumps 1.4e-14; bar 5e-5);
- nash6: EVs 3.4e-10 relative, root strategy identical.

Whole fictitious-play solves, which feed these numbers through 300-3000 iterations, amplify the last bits, at 300
and at 3000 iterations alike:

| spot | strategies | EVs |
|---|---|---|
| 4- and 6-player chip EV trees with an open and a flat | up to 1.0 at single classes | up to 1.9e-4 relative |
| FGS 4 players depth 2 | 0.29 at one class | 7.7e-5 relative |
| push/fold chip EV, FGS 6 and 9 players depth 1 | identical | identical |

This prompted the iterative-solver bar. Its reference-solve checks were not run, because the speed bar failed
first.

## 2. FGS thresholds by bracketed search (dropped)

Measured in-process before building anything (`exp2_search_study.patch`, a test-only study that applies on top of
`exp1_sum_order.patch`). Every threshold search of real FGS solves (BB ante 1bb first from the stack, blinds
1000/2000) was also run as a local bracketed search: from the current threshold, climb towards the better neighbour
with doubling steps, then a ternary search in the bracket.

| spot | searches | evaluations sweep / local | same threshold | different, values within 1e-9 | different, worse | worst value gap |
|---|---|---|---|---|---|---|
| ft6 depth 1 | 11,700 | 220,298 / 52,738 (4.2x) | 89.0 % | 0 | 11.0 % | 0.066 |
| ft6 depth 2 | 68,000 | 1,596,926 / 336,325 (4.7x) | 91.5 % | 0 | 8.5 % | 0.072 |
| ft9 depth 1 | 25,600 | 312,576 / 96,199 (3.2x) | 94.6 % | 0 | 5.4 % | 0.030 |
| 3 players depth 2 | 3,300 | 99,624 / 20,382 (4.9x) | 70.5 % | 0 | 29.5 % | 0.061 |

The search's value is multimodal in the window, because the ranking (`necombined.range`) is not this spot's EV
order. A local search lands on another local maximum in 5-30 % of searches, with real value gaps (up to 0.072 in
prize units). That fails "thresholds identical except where the two actions' EVs are within 1e-9" by a wide
margin. Seeding from the previous answer is what the sweep already does (its window moves with the best). No exact
shortcut exists: each threshold's value needs its own table rows.

## 3. DE-ICM window sized from the stack ratio (kept)

`theta_payout::mtt_de`. A table player's integrand summed over the places is at most `s_i exp(-s_i t)`, so all
that lies beyond `t` is at most `exp(-s_i t)` of the first prize. Each table now integrates up to the first node
where its smallest stack has `s t >= 44`, the paper's own margin at its 1e9 stack ratio (`exp(-44) < 1e-19`),
instead of the paper's window for every table. The step sizes are unchanged, since truncating the tail needs no
step change.

The field is worked out for the nodes asked for and extended on demand. Each node is computed on its own and each
table reads exactly its own nodes, so the results depend neither on the order tables are valued in nor on lanes
or threads. `THETA_DEICM_WINDOW=paper` keeps the whole window.

**Accuracy:** test `window_from_the_stacks_matches_the_whole_window` covers fields of 100-2,500 players (every step
size), stack ratios 2 to 1e8, and fields with 1-chip stacks.
- The largest difference from the whole window is **0** of the prize pool (bit-identical; bar 1e-12).
- 36-63 % of the nodes are used at ratios 2-1e4.
- Existing tests are unchanged and pass: Malmuth-Harville agreement, convergence on a 826-player field, lanes and
  many-tables bit-equality.
- Benchmarks: every end equity of mtt150 / mtt1000 (`exp3_ab/`, dumps) is identical, and so is every checksum of
  `exp3_direct.txt`.

**Speed** (`exp3_ab/`, 7 repeats; `exp3_direct.txt`, 3 alternating repeats of `fgs_bench mtt N 3` with 400
tables of 9 against a field of N):

| case | base | new | |
|---|---|---|---|
| mtt150 (ft9 + 150 others, Nash tree, 621 ends) | 0.070 s (CPU 0.31) | 0.060 s (CPU 0.18) | -14 % wall, -42 % CPU |
| mtt1000 | 0.180 s (CPU 1.44) | 0.120 s (CPU 0.76) | -33 % wall, -47 % CPU |
| DE-ICM 400 tables, field 150, batched / one at a time | 0.038 / 0.049 s | 0.018 / 0.023 s | 2.1x |
| field 1000 | 0.150 / 0.193 s | 0.070 / 0.089 s | 2.1-2.2x |
| field 5000 | 0.153 / 0.212 s | 0.072 / 0.099 s | 2.1x |

## Tests and gates

Final code: main 1401307 plus the tooling commits, the DE-ICM commit and docs. Gates (fast-test profile,
`CARGO_TARGET_DIR=.theta-target-b`, 2026-12-16 20:04-20:50, machine shared):

| Gate | Result |
|---|---|
| full suite (`cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast`, 3 test threads) | 1115 tests: **1114 passed**, 1 failed, 14 skipped (see below) |
| HRC-mode fixtures (in the suite, bit-exact) | passed: `nash_fixtures`, `review_fixtures`, `mc_fixtures`, `fgs_batch` (classic vs batched bit for bit) and the others |
| doctests (`cargo test --profile fast-test --doc --workspace`) | all ok |
| `scripts/slot.sh verify b` | the test binaries name only `/Users/kkhuong/code-wt-theta-b` |
| theta-check river_polar, river_srp, turn_srp | PASS (value diffs 0.001 / 0.070 / 0.010 % pot) |
| `scripts/check-docs.sh` | docs cover every operation and command |
| DE-ICM tests (`mtt_de::tests`, incl. the new window test) | pass |

The one failure is not from this branch: `golden_api`'s case `nash_leafnet_icm` (added on main in b419632, ICM
leaf net) prints a wall-clock time in its realization text ("sampling 0.0 s" recorded, "0.1 s" under load), and
the golden normalisation doesn't mask it. It fails only on timing, so it is flaky on a loaded machine. No golden
was re-recorded on this branch (DE-ICM changes no answer).

## Decisions for Kevin

- None needed to merge: DE-ICM is bit-identical on everything measured, and the tooling changes no answers.
- Experiment 1 is logged at 3-8 % on the solves that matter. Reviving it would need a different kernel (e.g. a
  layout that makes the range-table loads sequential), not a different summation order.
