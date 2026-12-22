# Preflop speed: FGS / ICM and Monte Carlo (2026-12-20)

The owner approved this on 2026-12-20: speed up the preflop engines without costing accuracy. Branch
`theta-preflop-speed`, based on origin/main efb0ec5 (theta-batch-1220). Two items: (A) FGS / ICM, the
enumerated preflop engines; (B) Monte Carlo preflop (sampled CFR). Everything kept here gives **the same bits**
as before, in every mode (HRC mode included). Principle 8's bar is therefore met trivially: the answers are
identical and no golden changed.

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS. It was shared all night with other agents' builds and tests
(load 60-145 at times) and with 4 leaf-net data workers. Timings were taken only by `scripts/bench.sh ab`
under the benchmark lock, with `~/Code/.bench_want_preflop` set so the data workers paused. Release builds
(fat LTO): base = origin/main efb0ec5, new = the branch tip. Binaries: `theta`, `fgs_bench`.

**Ante structure** of every preflop case: BB ante of 1bb posted first, from the stack (`bb_ante_first` /
`BigBlindAnteFirst`), no other ante. Blinds are 1000/2000 for the FGS and MTT cases and 50/100 for nash6 / mc6 /
mc6_det (25bb, 6-max). play100 uses Play's live ante: 1bb BB ante before the blind, from the stack.

## Profiles first (base, `sample`)

- **FGS** (`fgs_bench ft6 3`, one thread): `ThresholdSolver::fast_after_call` 45 %, the searches inlined in
  `Calculator::solve` 19 %, `after_push` 11 %, the overcall search's closure 10 %, allocator about 5 %,
  `betting::end_state` / `nash::settle_start` / `icm_many` / `icm` under 1 % each. The hot instructions are the
  13-term three-way sums (`three_way_sum`), a chain of dependent additions per overcaller (about 55 cycles of
  latency each). One candidate threshold of a search is valued at a time, behind memo lookups and branches, so
  the chains of different candidates barely overlap.
- **nash6** (one thread, 3000 iterations): `run_tasks` / `table_rows` 55 %, `triple_changes` 36 %.
- **mc6_det**: `McSolver::sample` 24 %, `runouts::showdown` (hand evaluation on the extra runouts) 22 %,
  `walk_one_ix` 9 %, `End::outcome` 6 %, `match_regrets` 6 %, `prepare_ix` 6 %, `Store::update` 6 %,
  `Deal::outcome` / dealing about 4 % each. `sample` is short code. Its time is branches on the strategy and on
  the random number, which resolve only at the end of the chain of regret loads, regret matching and the
  division, so they mispredict late.
- ICM itself (`icm_many`, `icm`, DE-ICM) is about 1 % of FGS, so ICM memoisation and SIMD have nothing left to win
  there. DE-ICM's window was already cut on 2026-12-16.

## What was kept

### A. FGS: threshold searches value four candidates side by side (`fgs.rs`)

In the fast order of work (`FgsMode::Batched`, the default; HRC's classic order keeps the old search), each
search (push, call, overcall) values its candidates in blocks of 4 (`search_blocked`, `BLOCK`). It does this
with lane versions of the code it ran one candidate at a time: `push_values`, `call_values`, `over_values`,
`after_call0_block`, `fast_after_call_block`. Each lane does exactly the operations of the scalar path on its
own threshold, in the same order. The lanes are only laid side by side, so the four 13-term sums overlap in the
core instead of waiting on each other.

The search tries the same candidates in the same order and makes the same comparisons. Its bounds only widen as
it goes: with `follow`, the best so far moves outwards, and without it the bounds are fixed. So every
candidate of a block is one the one-at-a-time search tries too. Nothing is wasted and the result is the same
threshold. The memo tables (`push_memo`, `call_memo`) are read and written exactly as before, with values of
the same bits.

Safety layer: the scalar search stays as the reference (`THETA_FGS=classic`, HRC's order). The test
`fgs_batch` compares classic and batched solves bit for bit (3-9 players, depths 1-3, knockout, progressive,
next level, dead small blind). Debug assertions cover the lane counts. No `unsafe`.

### B. Monte Carlo (`mc.rs`, `mc/branch.rs`, `mc/playout.rs`, `mc/linestats.rs`)

- **Plain updates when a worker has the tree to itself** (`Worker::shared`). `McSolver::run` (one thread,
  `&mut self`), `run_branch`, and `run_parallel` when it ends up with one thread update the regrets, sums and
  visit counter with a plain load and store (`Cell::add_owned`, `Store::count_visit`) instead of a
  compare-and-swap loop and an atomic add. These store the bits the first compare-and-swap would. Several
  threads still use the atomics.
- **Strengths evaluated per player when a showdown first needs them** (`Deal::outcome`). Before, the first
  showdown of a deal evaluated all six players' seven-card hands, though most showdowns are heads-up.
- **Deal vectors reused** (`Worker::spare`): no allocation per deal for hands, classes and strengths.

All three change only where and when the same numbers are computed. mc6_det (one thread, seed 7) gives the same
fingerprint, and HRC-mode Monte Carlo fixtures (`mc_fixtures`) pass bit-exact.

## Tried and dropped (measured slower)

| change | idea | result (rough, single-thread CPU, loaded machine) |
|---|---|---|
| vectorised `table_rows` (nash) | keep the 13 sums renumbered like the current row, so each row is added straight across in vector registers, the same products to the same sums; renumber (moves only) when the triple's order changes | answers identical, **nash6 +13 %**: LLVM split the pairs into scalar halves and stored the sums to the stack every row. Worth retrying with NEON intrinsics (an `unsafe` module) later |
| branchless action choice (MC `sample`) | pick the sure action and the sampled one with selects; advance the generator with a select (same draws) | answers identical, **mc6_det +12 %**: the walk then waits on the chosen index every time, where a predicted branch let it run ahead |
| warming children's regret rows (MC) | touch each preflop child's counter and the dealt class's regrets on entering a node | answers identical, mc6_det +2-3 % over the kept MC changes |

Not repeated (dropped before, results/speed_fgs_icm_2026-12-16): free summation order and bracketed threshold
search. Range-table layout (results/speed_pass_2026-12-17 §2): not revisited.

## Timings (`bench.sh ab`, medians of 3, alternating)

`scripts/bench.sh ab ~/Code/.theta-target-preflop/bins/base .../bins/final ab --reps 3 --only ...` took the lock at
23:38:22 on 2026-12-20 (load at start 2.72, with the data workers paused) and alternated base and new case by case
and repeat by repeat. Base = origin/main efb0ec5, new = 2b2daf4 (this branch's code). Raw runs are in
`ab/base/runs.tsv` and `ab/new/runs.tsv`, the log in `ab.log`. Wall seconds are medians of 3, with CPU seconds
alongside.

| case | base wall (CPU) | new wall (CPU) | change |
|---|---|---|---|
| fgs_ft6_2 (FGS depth 2, 6 players) | 0.51 (4.99) | 0.41 (4.01) | **-19.6 %** |
| fgs_ft9_2 (depth 2, 9 players) | 14.50 (147.2) | 11.63 (119.9) | **-19.8 %** (CPU -18.6 %) |
| fgs_ft8nl_2 (depth 2, 8 players, next level) | 5.33 (54.5) | 4.35 (43.8) | **-18.4 %** |
| fgs_ft6ko_2 (depth 2, knockout) | 0.56 (5.45) | 0.45 (4.38) | **-19.6 %** |
| fgs_ft6_3 (depth 3, 6 players) | 8.61 (89.1) | 6.84 (70.7) | **-20.6 %** |
| mtt1000 (MTT DE-ICM) | 0.10 | 0.10 | 0 (not touched) |
| nash6 (enumerated 6-max) | 1.47 (8.64) | 1.49 (8.77) | +1.4 %, noise: code not changed (one new repeat took 3.48 s under load) |
| mc6 (Monte Carlo, 11 threads) | 5.97 (62.5) | 5.95 (62.3) | -0.3 % |
| mc6_det (Monte Carlo, 1 thread, seed 7) | 3.39 (3.36) | 3.19 (3.18) | **-5.9 %** |
| play100 (Play blueprint) | 0.09 | 0.09 | 0 (10 ms resolution; play_matrix not touched) |

No case was flagged by `compare --tol`: no time over +3 %, no memory over +2 %, no answer outside the bars. fgs_ft9_3
(13 min a run) was skipped as agreed; it runs the same code as ft6_3 and ft9_2.

Item A: FGS is **18-21 % faster** at depths 2-3, in wall time and in CPU alike, with identical answers. Item B:
Monte Carlo on one thread is **6 % faster**; on 11 threads it is unchanged (the atomics stay, and the shared
regret lines dominate). That is under the 1.1-1.2x hoped for. PGO's 9-14 % (results/speed_pass_2026-12-17 §4)
came mostly from branch layout around the late-resolving sampling branches. The source-level forms of that
(branchless choice, row warming) measured slower, see above.

## Accuracy

Every compared answer is **identical to the last bit** (`compare --tol` verdict "identical"): the FGS checksums and
every dumped end equity (`raw/*.dump`), mtt1000, nash6, mc6_det (one thread, seed 7: the Monte Carlo answer check)
and play100. mc6 (11 threads, lock-free) is not repeatable run to run on either build by design, so it is not
compared. Its code path on several threads differs from base only in the deal vectors reused and the lazy
strengths, which change no number.

In-process checks:
- `fgs_batch` (theta-preflop tests): HRC's classic order (scalar search) against the default batched order (the
  blocked search) bit for bit, 3-9 players, depths 1-3, knockout and progressive bounties, next blind level,
  dead small blind; also `hrc_fixtures_same_bits`;
- Monte Carlo: `mc_fixtures` (HRC mode, bit-exact against HRC's recorded runs) and the theta-preflop mc tests;
- goldens: golden_api and golden_cli unchanged (no golden re-recorded; HRC-mode goldens included).

Principle 8's iterative-solver bar does not apply: no answer moved.

## GPU assessment (decided 2026-12-20: consider the GPU alongside the CPU)

Rough estimates; nothing built.

- **FGS threshold solves.** Thousands of independent small solves per depth (one future hand each). Each solve is
  a sequential 50-200-iteration search with heavy branching and memo tables, and needs f64: the end equities are
  held to 5e-5 and thresholds must be identical. Metal has no f64, so on Apple's GPU this would be an f32 or
  double-f32 port that cannot meet "identical thresholds". wgpu has no f64 on Metal either. CubeCL-CUDA has f64,
  but consumer NVIDIA cards run it at 1/64 rate. Estimate: no gain on this Mac, and at best 2-3x on a datacentre
  card (A100/H100, cloud) for a large port that would have to live in all three backends. **Not worth it.**
- **ICM** (`icm_many`, DE-ICM). About 1 % of FGS time; MTT DE-ICM is already 0.06-0.12 s and is held to 1e-12 of
  the prize pool (f64). **No.**
- **Monte Carlo sampled CFR.** Lock-free shared regrets with f64 atomic adds (none in Metal), a recursive,
  data-dependent walk per deal and a 16 KB-per-deal working set: warp divergence would dominate. The parallel
  part is hand evaluation on the extra runouts (about 20 %), and it is too fine-grained per deal to ship to a GPU.
  A GPU design would have to be a different algorithm (batched outcome-sampling over many deals with per-batch
  regret reductions). It would change answers and need the iterative-solver bar. **Not now; a research item.**
- **Enumerated nash table rows** (`table_rows`, 55 % of nash6). These are dense contractions over the 85 MB
  three-way table, the one preflop kernel that is GPU-shaped. But the sums decide answers and must stay f64
  (principle 8), and Metal has no f64. On CUDA f64 cards it might give 3-5x on that kernel, about 2x on nash6
  (1.6 s). **Not worth a three-backend port for a 1.6 s case;** revisit if enumerated 6-9-max trees grow.

Verdict: the preflop engines stay on the CPU. The postflop engine, which is f32-friendly, is where the GPU pays.

## Gates

- `scripts/test-affected.sh origin/main` (fast-test profile, CARGO_TARGET_DIR=~/Code/.theta-target-preflop):
  **713 tests run, 713 passed**, 9 skipped. This covers theta-preflop and every crate that depends on it,
  including golden_api and golden_cli (no golden changed, HRC-mode goldens included), fgs_batch, mc_fixtures and the
  doctests. Earlier, `cargo nextest -p theta-preflop`: 172 / 172 passed.
- `scripts/check-docs.sh`: docs cover every operation and command. `scripts/check-arch.sh --strict`: 0
  violations, unsafe gate 0 (no `unsafe` added).
- `scripts/secret-scan.sh origin/main..HEAD`: clean.
- Bench answers: identical (above).
