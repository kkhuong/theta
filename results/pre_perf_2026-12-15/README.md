# Preflop performance refactor, 2026-12-15 (stream W30 "pre-perf")

Kevin: "Optimize for performance in every way possible" and "make sure our internals have good memory layout
structure"; theta's internals need not look like HRC's or Pio's, only the externals stay compatible (HRC-style
preflop results, the `THETA_COMPAT=hrc` fixtures, the theta-api / CLI / MCP operations). Correctness bar: preflop
strategies identical to 4 decimals, 1e-5 relative on EVs and equities. Every change kept here is stronger than that:
**the same numbers to the last bit** (bit-for-bit tests against the code it replaces, identical JSON output of
`theta call nash`, identical benchmark checksums).

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS 26.5, shared with stream W29 (postflop) the whole time; every timing
taken under the shared benchmark lock (`locked.sh`). Release builds (fat LTO), `CARGO_TARGET_DIR=target-preperf`.

## Benchmarks (`bench.sh`, `summarize.py`)

Every run is a fresh process under `/usr/bin/time -l` (wall, user + sys CPU, peak RSS); the baseline binaries
(origin/main 154fb03, kept in `target-preperf/baseline`) and the new ones run interleaved, first one rotating each
round, so load hits both alike. `THETA_CACHE=off`, `THETA_TUNE=off` (built-in speed defaults: every core).

| name | what | settings |
|---|---|---|
| `tables` | load the two-way, three-way and FGS range tables | `fgs_bench tables` (theta's own numbers, not HRC mode) |
| `fgs_<spot>_<d>` | push/fold Nash tree under FGS depth `d`, every end valued | `crates/theta-core/examples/fgs_bench.rs`: BB 2000, SB 1000, **BB ante 1bb posted first from the stack** (`BigBlindAnteFirst`); ft9 stacks 18/11.5/25/14/9.5/21/16.5/12/23 bb, payouts 50/32/22/16/12.5/10/8/6.5/5; ft6 the first six; ft6ko knockout 4; ft8nl 8 players, next level 2500/1250 ante 2500 from depth 2 |
| `mtt150`, `mtt1000` | MTT ICM (DE-ICM) Nash tree, 2.2bb open + one flat call (621 ends) | ft9's table, 150 / 1000 players at other tables, 27 paid, BB ante 1bb first from the stack |
| `nash6` | enumerated multiway preflop tree | `theta call nash`: 6-max, 25bb (2500 chips, BB 100, SB 50), **BB ante 1bb (`bb_ante_first`, from the stack)**, tree 2.2bb open / all-in, 300 iterations, chip EV, max 3 per pot |
| `mc6` | Monte Carlo preflop solve | same spot, tree 2.2bb / 3x / all-in, `engine: monte_carlo`, 20M deals, 8 runouts (default), all threads |
| `play100` | Play vs theta's preflop blueprint build | `theta call play_new {"stack_bb":100,"ante":"live","first_button":"theta"}` with an empty `THETA_PLAY_DIR` (the blueprint is solved, not read from disk); `live` = 1bb BB ante posted before the blind, from the stack |

Reproduce: `bench.sh OUT 3 base=<dir with theta, fgs_bench> new=<dir> [-- bench...]`, then
`snake summarize.py OUT/runs.tsv base`; outputs are kept per run for `compare.py` (JSON, every number) and the
`checksum` lines (FGS / DE-ICM end equities). `baseline/` holds the first baseline run (3 rounds, baseline only).

## Before and after (final run, `final/`)

Medians of 3 fresh processes each, baseline (154fb03) and final (this branch) interleaved, under the benchmark lock,
2026-12-15 ~15:00 (W29 building in between windows). Wall and CPU (user + sys) in seconds, peak RSS
(`maximum resident set size`) in MB. Every FGS / DE-ICM checksum and every `nash6` / `play100` JSON output is the
same in both (`compare.py`: identical; `play100` differs only in its random session id; `mc6` is multi-threaded
Monte Carlo and not repeatable across runs in either build, its code is unchanged).

| benchmark | base wall s | base CPU s | base RSS MB | new wall s | new CPU s | new RSS MB | speed-up |
|---|---|---|---|---|---|---|---|
| tables | 0.270 (n=3) | 0.26 | 335 | 0.200 (n=3) | 0.25 | 241 | 1.35x |
| fgs_ft6_1 | 0.310 (n=3) | 0.61 | 344 | 0.240 (n=3) | 0.58 | 250 | 1.29x |
| fgs_ft9_1 | 0.810 (n=3) | 4.75 | 371 | 0.700 (n=3) | 4.51 | 273 | 1.16x |
| fgs_ft8nl_1 | 0.510 (n=3) | 2.36 | 359 | 0.420 (n=3) | 2.19 | 263 | 1.21x |
| fgs_ft6ko_1 | 0.300 (n=3) | 0.62 | 344 | 0.230 (n=3) | 0.60 | 250 | 1.30x |
| fgs_ft6_2 | 0.940 (n=3) | 6.11 | 348 | 0.840 (n=3) | 5.76 | 253 | 1.12x |
| fgs_ft6ko_2 | 1.010 (n=3) | 6.68 | 348 | 0.850 (n=3) | 6.06 | 253 | 1.19x |
| fgs_ft8nl_2 | 7.800 (n=3) | 65.09 | 368 | 7.380 (n=3) | 61.02 | 274 | 1.06x |
| fgs_ft9_2 | 20.700 (n=3) | 174.85 | 386 | 18.700 (n=3) | 160.84 | 289 | 1.11x |
| fgs_ft6_3 | 12.610 (n=3) | 108.32 | 378 | 11.590 (n=3) | 98.73 | 281 | 1.09x |
| fgs_ft6ko_3 | 13.810 (n=3) | 116.51 | 380 | 12.720 (n=3) | 107.91 | 282 | 1.09x |
| mtt150 | 0.300 (n=3) | 0.56 | 362 | 0.230 (n=3) | 0.53 | 268 | 1.30x |
| mtt1000 | 1.040 (n=3) | 5.72 | 364 | 0.370 (n=3) | 1.68 | 270 | 2.81x |
| nash6 | 2.930 (n=3) | 19.06 | 230 | 1.870 (n=3) | 9.82 | 154 | 1.57x |
| mc6 | 7.230 (n=3) | 62.34 | 10 | 7.130 (n=3) | 62.55 | 10 | 1.01x |
| play100 | 0.100 (n=3) | 0.09 | 8 | 0.100 (n=3) | 0.10 | 7 | 1.00x |

Summary: enumerated 6-max preflop 1.57x and half the CPU, 33% less memory; DE-ICM 2.8x at 1000 other players;
small FGS spots and table load 1.2-1.35x (load time dominates them); FGS depth 2-3 1.06-1.19x; every preflop process
that loads the tables about 95 MB smaller. Monte Carlo and Play's blueprint: unchanged (see below).


## What changed (each measured on its own, A/B interleaved, before it was kept)

1. **Preflop table loading** (`native/equity.rs` `table_doubles`, `preflop3.rs`, `preflop.rs`). The three-way table
   (85 MB of doubles) was built from its file through the decompressed section, its byte planes, two copies of the
   counts and the HRC corrections; now the counts are read straight from the decompressed section into the doubles
   and the corrections (HRC mode) are applied in place, streaming. Peak RSS of every preflop run about 95 MB lower
   (335 -> 241 MB loading the tables), three-way load 0.115 -> 0.09 s. Test: `direct_doubles_match_counts` (both
   tables, both sets of numbers, every encoding).
2. **FGS's range table** (`fgs.rs` `TripleTable::build`, 92 MB). Was a single pass over all 4.8M ordered triples
   reading the 85 MB table at random; now (1) the 818,805 sorted triples are gathered in ranking order into the
   table itself, one plane per task on the FGS threads (`threads.fgs`), (2) the running sums go over it in place (a row is only read
   before it is overwritten, argued in the code), with the additions of the single pass in the same order. FGS table
   build 0.20 -> 0.13 s; with (1) `tables` 0.34 -> 0.25 s and FGS depth 1 on 6 players 0.36 -> 0.25 s. Test:
   `triple_table_matches_one_pass` (every entry, HRC's and theta's numbers, 1/3/11 threads). A first try that split the
   13 outcomes over threads, each reading the big table at random, used 7x the CPU for no gain and was replaced.
3. **FGS end equities in one flat array** (`EndEquities`, `EndBlock`): one block of `players x outcomes` per all-in
   set instead of `Vec<Vec<Vec<Vec<Vec<f64>>>>>`, and no copy into flat arrays per solver.
4. **FGS threshold solver** (`fgs.rs`): the 13-term three-way sum has one copy per outcome renumbering (constant
   offsets, no bounds checks inside; `preflop3::sorted_id`, `PERMS`); the call and overcall thresholds have flat
   mirrors for the hot path (one load instead of two or three dependent ones); the memo arrays (0.3 MB at 6 players,
   1 MB at 9) are reused per thread with generation tags instead of being allocated and cleared for each of the tens
   of thousands of hands of a deep simulation. Depth 2-3 about 10% faster (ft6 depth 3 10.5 -> 9.4 s).
5. **Enumerated three-way showdown updates** (`nash.rs` `table_rows`, `triple_changes`). The table task's 13 sums
   stay in registers with constant renumbering offsets (they were read-modify-writes through a table of offsets), and
   the reach weights of a three-player node keep `weight_c[x]` / `weight_d[x]` in registers while `x` is the first of
   the pair, leaving the total's chain as the only dependent one. Tests: `table_rows_match_add_results`,
   `triple_changes_match_reference` (vs the first versions, sparse and dense reaches, bit for bit). nash6 2.53 ->
   1.68 s, CPU 17.6 -> 9.6 s, peak RSS 230 -> 154 MB.
6. **DE-ICM field** (`mtt_de.rs` `field_lanes`). The product over the players at other tables only keeps the
   coefficients up to the last paid place: each step makes coefficient `r` from `r` and `r - 1`, so the kept ones are
   exactly the same, and the dropped ones only added `0 * O_b` to each prize sum. 1000 others with 27 paid: 27
   coefficients per player instead of up to 1000. mtt1000 1.05 -> 0.37 s (2.8x), mtt150 1.24x. Test:
   `field_lanes_match_one_node_at_a_time` now also with places paid fewer than / more than the field and zero
   prizes between paid ones, against the whole polynomial (`THETA_ICM=classic`'s path, unchanged).

## Portability (Kevin's rule, 2026-12-15: x86_64 and aarch64; Linux, Windows, macOS)

Checked over the whole diff (`git diff 154fb03 -- theta/crates`):
- **No SIMD intrinsics, no `target_arch` / `cfg(target_os)` code, no `unsafe`.** The kernels are plain scalar Rust
  (per-renumbering copies via const generics, sums in local arrays); whatever vectorising LLVM does keeps each
  lane's IEEE operations, and Rust never fuses a multiply and an add on its own, so the bits are the same on every
  target. Nothing needs a scalar fallback because nothing is SIMD-only.
- **No allocator assumptions.** The FGS memo arrays are reused per thread (thread-local pool, generation tags)
  instead of relying on how any allocator hands out zeroed pages; the table decode simply allocates its result
  once. Works the same with mimalloc (the CLI), the system allocator (fgs_bench) or any other.
- **No machine constants.** Thread counts come from the tuned knobs: the enumerated tasks use `threads.nash`
  (`threads_for(Workload::Nash)`), FGS's range-table build `threads.fgs` (this was `resources::threads()` in the
  first commit and was switched), DE-ICM `threads.icm` and lanes `deicm.lanes` (unchanged). Work pieces are
  structural, not tuned sizes: one plane of the range table per task, one three-way table task per piece
  (`TABLE_ROWS = N`, i.e. no cutting; 13-row pieces were measured and not kept). The memo sizes (`CALL_SLOTS`) are
  W18's, unchanged. The timings in this file are from the M3 Pro; only the speed-ups depend on the machine.

## Tried and rejected (measured, reverted)

- **Splitting the enumerated table tasks into 13-row pieces** for load balance: 0.98x vs one piece per task (kept
  one piece).
- **256 call-memo slots** in the FGS threshold solver (64 now): 0.92-0.99x (the misses are new keys, as W18 found).
- **A memo of three-way equities per three seats and player** (keyed by push / call / overcall thresholds, so it
  survives overcall changes that clear `after_call0`'s memo): 0.87-0.96x; the lookups cost more than the 13-term
  sums they saved.
- **Splitting FGS's range-table build by outcome over threads** (each thread reading the 85 MB table at random): no
  wall gain, 7x CPU (replaced by item 2).
- Not benchmarked: FGS depth 3 for ft9 and ft8nl (minutes per run, several per window, beyond the 10-minute
  timing windows agreed with W29); the code paths are the ones ft6 / ft6ko depth 3 time.
- Not attempted: GPU (W18's result stands: no doubles in Metal, single precision fails the bar); f32 tables (would
  change the results); changing FGS's threshold searches (start nearer the previous answer, narrower sweeps): that
  changes which thresholds are found, so it fails the bit-for-bit bar and very likely the 4-decimal one; only the cost
  of each evaluation was reduced. Monte Carlo (`mc6`) and Play's blueprint (`play100`, 0.09 s) were profiled and left
  as they are: MC's time is spread over hand evaluation, sampling and regret updates with no single hot spot, and
  the blueprint build takes 30-100 ms.

## Where the time goes now

- FGS depth 3 (ft6, one Time Profiler run): the threshold solver's push sweeps (`after_push` -> `after_call0` ->
  `fast_after_call`) about a third, call searches a fifth, overcall searches ~16%, the search loops themselves ~12%,
  setting up each hand's end states (`end_states_of`, `settle_start`, ICM, allocation) ~8%. The chains of 13
  dependent additions per three-way term set the pace; their order is part of the result.
- Enumerated nash: `triple_changes` (its total is one dependent chain of additions), then the table tasks.
- Table load (0.22-0.25 s of every fresh process that needs them): zstd decompression of the three-way counts and
  the single-threaded running sums of FGS's table.

## Tests

- `cargo test --release --workspace --no-fail-fast` (after the last code change but one; the last one only switched
  the range-table build's thread count to `threads.fgs`, then `cargo test --release -p theta-core --lib -- fgs::`
  passed again): 123 test binaries, **1067 passed, 0 failed**, 11 ignored. It includes the `THETA_COMPAT=hrc`
  fixtures (`nash_fixtures`, `review_fixtures`, `fixed_review`, `mc_fixtures`), `fgs_batch` (classic vs default
  bit for bit), `icm_matches_classic_bit_for_bit`, theta-api's `fgs_depth`, `cancel`, `tuning`, `threads`.
- New bit-for-bit tests: `native::equity::direct_doubles_match_counts`, `fgs::tests::triple_table_matches_one_pass`,
  `preflop3::tests::sorted_id_is_sorted`, `nash::kernel_tests::{table_rows_match_add_results,
  triple_changes_match_reference}`, `mtt_de::tests::field_lanes_match_one_node_at_a_time` (more prize structures).
- `scripts/check-docs.sh target-preperf/cur/theta`: docs cover every operation and command; `docs/operations.md`
  is current (no operation or option changed).

## Coordination notes

- Worktree `/Users/kkhuong/code-wt-preperf` (branch `theta-pre-perf`, from 154fb03): the first agent worktree was
  removed while builds were blocked, so the work restarted here (`git worktree add`, the repository's convention).
- Two slips against the benchmark lock, both early: one profiling command ran while W29 held the lock (a failed
  `mkdir` did not stop the commands after it; it was stopped within about 3 minutes and W29's lock was left alone),
  and one ~10 s incremental build started while W29 held it. Afterwards every timing and profile ran through
  `locked.sh` and every build through a wrapper that waits for the lock to be free.
