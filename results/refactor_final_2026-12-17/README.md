# Refactor final benchmark: phase 0 baseline vs the finished refactor (2026-12-17)

The last item of phase 6 in [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md): the whole benchmark suite,
the code before the refactor against the code after it, in one window.

- **Base:** b09eefc, the commit whose binaries made the phase 0 baseline
  ([refactor_baseline_2026-12-16](../refactor_baseline_2026-12-16/README.md); phase 0 changed no production code on
  top of it). Built in a temporary worktree (`~/code-wt-theta-base`, its own `CARGO_TARGET_DIR`).
- **Final:** main 6ad372e (every code phase 0-6 merged). Built in a temporary worktree (`~/code-wt-theta-final`).
- Both: `cargo build --release` (fat LTO) of `theta` and the examples `pf_perf`, `pf_mem`, `pf_perf_play`,
  `fgs_bench` (base: in theta-postflop / theta-api / theta-core; final: theta-postflop / theta-play / theta-preflop),
  copied to one folder per side. Worktrees and build folders deleted afterwards.
- **Runner:** `scripts/bench.sh ab BASE_BIN FINAL_BIN results/refactor_final_2026-12-17/ab --reps 3` (main's
  bench.sh: the lock first, then a quiet machine; base and final alternate case by case and repeat by repeat, which
  side goes first alternating), every case of the suite including the long FGS depth-3 ones. The flagged cases
  again with 5 repeats: `--only save,conc_turn4,river,river2k,play_river,fgs_ft8nl_3` ([ab5/](ab5/)).
- **Machine:** M3 Pro (5 P + 6 E cores), 18 GB, macOS 26.5.1. No other agent was running: the lock was free, load
  2.7 at the start (06:27), the runs took 06:27-08:28 and 08:29-09:08; the load during them is the benchmark's own
  (about 11 on the every-core cases).
- **Settings** as in `scripts/bench.sh`: `THETA_CACHE=off THETA_TUNE=off`, `THETA_COMPAT` unset (theta's own numbers),
  preflop tables from a filled table cache except `tables_cold`.
- **Ante structure:** postflop cases no ante (the pot is dead money at the root); preflop cases a 1bb BB ante posted
  first, from the stack (`bb_ante_first`), no other ante; play_turn / play_river Play's no-ante structure (blinds
  100/200); play100 Play's `live` structure, a 1bb BB ante from the stack.

Files: [ab/base](ab/base/summary.md), [ab/new](ab/new/summary.md) (each `runs.tsv`, `summary.tsv`, `meta.txt`,
first-repeat outputs in `raw/`), [ab.log](ab.log) (every process and `compare --tol base new`), [ab5/](ab5/) and
[ab5.log](ab5.log), [compare_vs_phase0.txt](compare_vs_phase0.txt) (`bench.sh compare --tol` of the final side
against the stored phase 0 baseline), [pio_lock/](pio_lock/) (the Pio walk check below), [table.sn](table.sn)
(makes the tables below from two `summary.tsv`).

## Summary

- **Answers:** every fingerprint is identical between the code before and after the refactor (31 of 32 cases; mc6,
  multi-threaded Monte Carlo, is never compared, and its repeatable twin mc6_det is identical). The one difference
  is play100's settings text, `posted before the blind` -> `posted after the blind`: the owner's approved change of the
  default BB-ante order to blind first ([bb_blind_first_2026-12-16](../bb_blind_first_2026-12-16/README.md)); with
  100bb stacks the chips and every number are the same. `compare --tol` finds nothing else.
- **Accuracy-contract changes:** none of the changes allowed to move bits moved a benchmark answer. The DE-ICM window
  (mtt150, mtt1000) was identical to the last bit by design and is here too; the EQR definition (pot-share EV, then
  GTO Wizard's pot), the 3-way kernel and the 3-way estimate touch no case of this suite (EQR is display output the
  fingerprints do not include; the suite has no 3-player solve). Their own checks are in
  [ev_eq_eqr_2026-12-16](../ev_eq_eqr_2026-12-16/README.md), [eqr_gtow_pot_2026-12-17](../eqr_gtow_pot_2026-12-17/README.md),
  [multiway_kernel_2026-12-16](../multiway_kernel_2026-12-16/README.md) and
  [refactor_phase6_small_2026-12-17](../refactor_phase6_small_2026-12-17/README.md) (item 2).
- **Faster:** tournament ICM (MTT) Nash trees: mtt1000 -39 % wall / -48 % CPU, mtt150 -17 % / -43 % (the DE-ICM
  window sized from the stack ratio, [speed_fgs_icm_2026-12-16](../speed_fgs_icm_2026-12-16/README.md) experiment 3).
  The flop report -9.6 % wall at -1.0 % CPU (the same work spread better over the cores; phase 3's A/B saw -5.4 %).
  FGS depth 1 -9 to -14 % wall on sub-second runs (CPU -2 to -3 % on ft9 / ft8nl, equal on ft6). treebuild -6 %
  (one 10 ms tick).
- **Equal (within 2 %):** everything else, including the long cases: K72r flop 111.3 -> 112.1 s wall, CPU -0.1 %;
  FGS depth 2 and 3, nash6, Monte Carlo, Play, saves, the concurrent cases.
- **Memory:** private memory (footprint) equal except FGS depth 3, whose peak depends on thread timing (below).
  The tiny postflop processes (river, river2k, play_river) and the conc_turn4 processes have about 0.3-0.5 MB more
  resident memory with the same footprint: phase 1's evaluator tables, shared read-only pages (noted in phases 1
  and 2). The Pio walks use 46 MB less (phase 6's lock fix, below).
- **Regressions over 2 %:** none that is a code regression. Diagnosis of each flag below.

## Table: base (before the refactor) vs final, medians of 3

Wall and CPU in seconds, memory in MB (10^6 bytes; `/usr/bin/time -l`: footprint = private memory, peak RSS includes shared
and file-mapped pages). Concurrent cases: wall of the round, CPU / memory of the whole round (footprint: the
largest process).

| case | wall s base | final | change | CPU s base | final | change | footprint MB base | final | change | peak RSS MB base | final | answers |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| k72r | 111.260 | 112.120 | +0.8 % | 1134.67 | 1133.83 | -0.1 % | 4654.2 | 4654.6 | +0.0 % | 4650.9 | 4653.8 | same |
| turn | 0.290 | 0.280 | -3.4 % | 2.85 | 2.86 | +0.4 % | 35.9 | 36.0 | +0.3 % | 36.9 | 37.5 | same |
| river | 0.000 | 0.000 | 0 | 0.00 | 0.00 | 0 | 1.8 | 1.8 | +0.0 % | 2.8 | 3.1 | same |
| river2k | 0.120 | 0.120 | +0.0 % | 0.11 | 0.12 | +9.1 % | 1.8 | 1.7 | -5.6 % | 2.8 | 3.1 | same |
| report | 68.520 | 61.940 | -9.6 % | 547.76 | 542.43 | -1.0 % | 1090.1 | 1115.1 | +2.3 % | 1123.5 | 1142.6 | same |
| play_turn | 1.250 | 1.270 | +1.6 % | 10.68 | 10.71 | +0.3 % | 64.2 | 63.3 | -1.4 % | 65.0 | 64.6 | same |
| play_river | 0.040 | 0.040 | +0.0 % | 0.03 | 0.03 | +0.0 % | 1.9 | 1.9 | +0.0 % | 2.8 | 3.0 | same |
| save | 0.260 | 0.270 | +3.8 % | 2.35 | 2.35 | +0.0 % | 143.6 | 140.8 | -1.9 % | 149.8 | 147.6 | same |
| conc_turn4 | 1.293 | 1.313 | +1.5 % | 9.77 | 9.87 | +1.0 % | 101.5 | 101.4 | -0.1 % | 105.4 | 107.6 | same |
| treebuild | 0.160 | 0.150 | -6.3 % | 0.15 | 0.14 | -6.7 % | 199.9 | 200.0 | +0.1 % | 200.5 | 201.1 | same |
| tables_cold | 0.300 | 0.290 | -3.3 % | 0.46 | 0.47 | +2.2 % | 227.8 | 251.4 | +10.4 % | 337.6 | 337.5 | same |
| tables_warm | 0.030 | 0.030 | +0.0 % | 0.02 | 0.01 | -50.0 % | 2.1 | 2.1 | +0.0 % | 203.5 | 179.9 | same |
| fgs_ft6_1 | 0.070 | 0.060 | -14.3 % | 0.37 | 0.37 | +0.0 % | 12.1 | 12.4 | +2.5 % | 213.5 | 190.4 | same |
| fgs_ft9_1 | 0.460 | 0.410 | -10.9 % | 4.09 | 3.99 | -2.4 % | 38.1 | 37.7 | -1.0 % | 239.6 | 215.7 | same |
| fgs_ft8nl_1 | 0.220 | 0.200 | -9.1 % | 1.95 | 1.89 | -3.1 % | 25.0 | 25.1 | +0.4 % | 226.6 | 203.2 | same |
| fgs_ft6ko_1 | 0.050 | 0.050 | +0.0 % | 0.35 | 0.35 | +0.0 % | 12.7 | 12.5 | -1.6 % | 214.1 | 190.4 | same |
| fgs_ft6_2 | 0.530 | 0.530 | +0.0 % | 5.24 | 5.26 | +0.4 % | 15.3 | 15.7 | +2.6 % | 216.7 | 193.7 | same |
| fgs_ft9_2 | 15.290 | 15.330 | +0.3 % | 156.24 | 156.29 | +0.0 % | 56.0 | 59.9 | +7.0 % | 257.4 | 238.0 | same |
| fgs_ft8nl_2 | 5.770 | 5.770 | +0.0 % | 57.72 | 58.15 | +0.7 % | 37.3 | 37.3 | +0.0 % | 238.7 | 215.3 | same |
| fgs_ft6ko_2 | 0.610 | 0.560 | -8.2 % | 5.72 | 5.67 | -0.9 % | 15.7 | 16.0 | +1.9 % | 217.1 | 193.9 | same |
| fgs_ft6_3 | 10.100 | 10.300 | +2.0 % | 95.68 | 96.50 | +0.9 % | 47.9 | 47.6 | -0.6 % | 249.2 | 225.5 | same |
| fgs_ft9_3 | 663.560 | 670.390 | +1.0 % | 6787.78 | 6768.81 | -0.3 % | 715.1 | 619.0 | -13.4 % | 1117.6 | 950.8 | same |
| fgs_ft8nl_3 | 224.930 | 224.360 | -0.3 % | 2253.18 | 2237.81 | -0.7 % | 301.8 | 331.3 | +9.8 % | 553.5 | 598.6 | same |
| fgs_ft6ko_3 | 10.190 | 10.190 | +0.0 % | 103.12 | 104.39 | +1.2 % | 48.6 | 47.6 | -2.1 % | 249.9 | 225.5 | same |
| mtt150 | 0.060 | 0.050 | -16.7 % | 0.30 | 0.17 | -43.3 % | 30.6 | 31.0 | +1.3 % | 232.3 | 209.1 | same |
| mtt1000 | 0.180 | 0.110 | -38.9 % | 1.44 | 0.75 | -47.9 % | 32.6 | 31.9 | -2.1 % | 234.2 | 210.0 | same |
| nash6 | 1.550 | 1.530 | -1.3 % | 8.83 | 8.91 | +0.9 % | 36.6 | 36.7 | +0.3 % | 149.0 | 125.5 | same |
| mc6 | 6.080 | 6.040 | -0.7 % | 63.08 | 62.75 | -0.5 % | 6.1 | 6.1 | +0.0 % | 10.2 | 10.2 | not compared |
| mc6_det | 3.090 | 3.100 | +0.3 % | 3.08 | 3.09 | +0.3 % | 4.6 | 4.6 | +0.0 % | 8.9 | 8.9 | same |
| play100 | 0.090 | 0.090 | +0.0 % | 0.09 | 0.09 | +0.0 % | 4.3 | 4.3 | +0.0 % | 7.7 | 7.6 | differs (approved text, below) |
| conc_fgs4 | 71.294 | 70.603 | -1.0 % | 563.42 | 560.79 | -0.5 % | 125.1 | 132.9 | +6.2 % | 944.8 | 854.5 | same |
| conc_nash6_4 | 4.148 | 4.128 | -0.5 % | 28.97 | 28.96 | -0.0 % | 139.7 | 139.7 | +0.0 % | 589.6 | 495.4 | same |

The 5-repeat rerun of the flagged cases ([ab5/](ab5/), 08:29-09:08):

| case | wall s base | final | change | CPU s base | final | change | footprint MB base | final | change | peak RSS MB base | final | answers |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| river | 0.000 | 0.000 | 0 | 0.00 | 0.00 | 0 | 1.8 | 1.8 | +0.0 % | 2.8 | 3.1 | same |
| river2k | 0.120 | 0.120 | +0.0 % | 0.11 | 0.12 | +9.1 % | 1.8 | 1.8 | +0.0 % | 2.8 | 3.1 | same |
| play_river | 0.040 | 0.040 | +0.0 % | 0.03 | 0.03 | +0.0 % | 1.9 | 1.9 | +0.0 % | 2.8 | 3.0 | same |
| save | 0.290 | 0.270 | -6.9 % | 2.36 | 2.35 | -0.4 % | 142.6 | 143.6 | +0.7 % | 148.8 | 150.3 | same |
| conc_turn4 | 1.304 | 1.300 | -0.3 % | 9.84 | 9.89 | +0.5 % | 101.6 | 101.5 | -0.1 % | 105.4 | 107.6 | same |
| fgs_ft8nl_3 | 220.950 | 224.540 | +1.6 % | 2232.80 | 2252.53 | +0.9 % | 270.7 | 320.7 | +18.5 % | 522.9 | 547.1 | same |

## The flags, one by one

| case | flag | diagnosis |
|---|---|---|
| save | wall +3.8 % (3 repeats) | one 10 ms clock tick (0.26 vs 0.27 s), CPU equal (2.35 s both). 5 repeats: -6.9 % wall, CPU -0.4 %. Noise. |
| river, river2k, play_river | peak RSS +7 to +11 % (2.8 -> 3.0-3.1 MB) | +0.3 MB of shared, read-only pages (phase 1's one evaluator with its five- and six-card tables), footprint equal (1.8 / 1.8 / 1.9 MB). As phases 1 and 2 found; not private memory. |
| conc_turn4 | peak RSS +2.1 % | the same +0.5 MB per process (4 processes), footprint equal (101.5 vs 101.4 MB). |
| report | footprint +2.3 % (1,090 -> 1,115 MB) | the repeats overlap: base 1,090 / 1,122 / 1,076 MB, final 1,115 / 1,126 / 1,084 MB; the report's peak depends on which flops are in memory at once. Not flagged by RSS (+1.7 %). |
| fgs_ft8nl_3 | peak RSS +8.1 % (3 repeats), footprint +18.5 % (5 repeats) | FGS depth 3's peak memory is bimodal on **both** builds and moves with thread timing: per process the footprint lands near 267-276 MB or 302-340 MB. Base: 311, 276, 302 + 329, 267, 270, 275, 271 MB; final: 333, 331, 273 + 333, 321, 340, 273, 268 MB; the final build landed high in 5 of 8 runs, the base in 3 of 8. Its sibling fgs_ft9_3 went the other way (footprint -13.4 %, base 715 / 790 / 588, final 724 / 591 / 619 MB), and phase 2 saw the same swing in both directions with an unchanged preflop engine (ft8nl_3 +16 %, ft9_3 -17 %). CPU equal (+0.9 % / -0.7 % in the two runs), answers identical. The FGS code changed in the refactor only by moves and the explicit HRC option (FGS's process-wide table cache is kept per mode; one mode runs here). Read as thread timing, not a regression; if it matters, a 10+ repeat run of both would show the two modes' frequencies. |
| play100 | ANSWER | the approved text change above. |

Not flagged but worth a word:

- **Preflop RSS in the base column** is about 23 MB above what the same base commit recorded in phase 0 (tables_warm
  203.5 vs 179.9 MB, every FGS / MTT / nash case likewise), and base's tables_cold footprint 23 MB below its phase 0
  record (227.8 vs 251.3 MB), while the final build matches phase 0's record on every one of these (tables_warm 179.9,
  fgs_ft6_1 190.4 MB RSS, tables_cold 251.4 MB footprint). The table pages counted as mapped instead of private on the base side in
  this window; the cause was not tracked further, since it is on the old build's side and the private totals agree.
  So for preflop memory read the final column against phase 0 ([compare_vs_phase0.txt](compare_vs_phase0.txt)):
  every preflop case within 0.3 % of its phase 0 RSS.
- **Against the stored phase 0 numbers** (taken on a shared machine on 2026-12-15/16), play_turn reads +15.5 % and
  fgs_ft6_3 +10.6 % wall; in this window's A/B the same cases are +1.6 % and +2.0 % (CPU +0.3 % / +0.9 %): the old
  build is as slow as the new one today, so those are window differences, not the refactor. fgs_ft9_3 reads -7.4 %
  for the same reason the other way.

## The Pio walk and the Mutex -> RwLock change (+2.3 % CPU?)

Phase 6's smaller items replaced the Pio walks' per-decision `std::sync::Mutex` slots with `RwLock`s (7a45ed5:
-45.7 MB on the K72r v4_small walk) and read +2.3 % CPU on a busy machine
([refactor_phase6_small_2026-12-17](../refactor_phase6_small_2026-12-17/README.md) item 6). Checked again on the
quiet machine: `theta-upi` built `--release` at 7a45ed5's parent (4d62e5b, "before") and at 7a45ed5 ("after"), the
same script (`results/refactor_phase6_small_2026-12-17/pio_memory/ab.sh`: `tools/upi-harness/scripts/flop_srp.upi`,
K72r, `auto` = v4_small, 20 steps, no ante), 3 runs each alternating, under the benchmark lock after the quiet wait
(`bench.sh lock --quiet`), 09:11-09:18 ([pio_lock/](pio_lock/)):

| side | wall s (runs) | CPU s (runs) | median CPU | footprint MB (median) | RSS MB (median) |
|---|---|---|---|---|---|
| before (Mutex) | 84.1, 74.7, 71.7 | 745.0, 710.4, 700.6 | 710.4 | 6,407.1 | 6,391.0 |
| after (RwLock) | 71.4, 91.6, 70.6 | 701.5, 763.4, 699.5 | 701.5 | 6,361.0 | 6,354.8 |

**Verdict: the +2.3 % CPU is refuted.** Median CPU -1.3 % after the change; leaving out each side's one slow run
(the first run of the window, and one after run), 700.6 / 710.4 against 699.5 / 701.5 s: equal. The footprint saving
is confirmed: -46.0 MB (-0.72 %), RSS -36 MB (MB = 10^6 bytes, as phase 6 counted). The replies (EVs, MES, exploitability) are identical in all six runs.
As phase 6 reasoned, the lock is an uncontended atomic either way; the earlier +2.3 % was the load of that window.

## What got faster or slower, and why (from the phase results)

- **Preflop / ICM:** the DE-ICM integration window sized from the table's stack ratio (2.1-2.3x faster ICM step,
  identical bits) is the one large win in this suite: MTT trees 17-39 % faster wall. Phase 2's memory-mapped,
  shared preflop tables keep concurrent preflop runs on one physical copy (conc_nash6_4 RSS 495 MB in both phase 0 and
  final; the per-process private memory unchanged). Enumerated Nash, FGS and Monte Carlo were moved, not changed:
  equal.
- **Postflop heads-up:** K72r, turn, river, saves and Play's re-solves are equal: the arena moved before phase 0,
  and the refactor's postflop work (one engine for 2 and 3 players, Pio's state out of the node types, the session
  layer into theta-study) kept the kernels. The showdown sweep kept its unchecked reads because the bounds-checked
  version cost K72r 2.9 % CPU (phase 6, unsafe). The flop report's wall time fell 9.6 % at equal CPU.
- **3-player postflop** (not in this suite): 2-4.5x faster kernels and 25 % less memory, identical answers
  ([multiway_kernel_2026-12-16](../multiway_kernel_2026-12-16/README.md), phase 2).
- **Pio walks** (not in this suite): -46 MB on K72r v4_small, CPU equal (above).
- **Long-running processes:** the resource manager (phase 4) brought the soak test's memory back under its
  reference instead of growing ([refactor_phase4_2026-12-16](../refactor_phase4_2026-12-16/README.md)).
- **Nothing got slower** by more than noise.
