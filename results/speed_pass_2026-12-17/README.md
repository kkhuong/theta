# Speed pass, night of 2026-12-17 (slot b, branch theta-speed-1)

Kevin approved the whole micro-optimisation pass (2026-12-17; docs/ROADMAP.md, "Order after the refactor", item 2).
Priorities, in order: (1) postflop memory for GTO Wizard-exact trees, (2) the range-table layout for FGS and
enumerated preflop, (3) gate 0 of the GTOpen sampling idea, (4) build-level wins (PGO, target-cpu=native), (5)
profile-driven micro work. Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS, shared with other agents all night
(their builds, tests, editors: 4.5 GB wired and 5-11 GB in use by others at the times measured). Timings only under
`scripts/bench.sh lock --quiet` (load under 3, no rustc / cargo) or `bench.sh ab`; release builds (fat LTO).

**Ante structure** of every case: postflop cases have no ante (the pot is dead money at the root; the GTO Wizard trees
are from its `MTTGeneral` 40.125 library: ante 0.125bb from every player, from the stack, already in the 6.1bb flop
pot); preflop cases post a BB ante of 1bb first, from the stack (`bb_ante_first`), no other ante.

## 1. Postflop memory: the compact storage (`storage: "compact"`)

### Where the bytes of the GTO Wizard-exact flop tree go (before)

The tree of results/raise_levels_2026-12-17 (Ks7d2c, 40bb BTN vs BB SRP, GTOW's flop menus, the saved turn street's
sizes per raise level, the saved river's sizes, `allin_commit` 0.65 on the flop and turn, min-raise; `compare_gtow.js
--flop --no-river`; the request is the one `compare_gtow.js --flop --estimate` sends). Counted exactly by theta-postflop's `Builder::count`
(which now also counts entries per street, `TreeCount::street_entries`):

| | flop | turn | river | all |
|---|---|---|---|---|
| decisions | 36 | 29,400 | 5,230,848 | 5,260,284 |
| regret entries (actions x hands of the acting player; 815 BB hands, 639 BTN hands) | 75,608 | 61,699,036 | 9,472,868,160 | 9,534,642,804 |

Plus 29,484 chance nodes, 3,927,384 folds and 5,313,168 showdowns: 14,530,320 nodes. **99.35 % of the entries are on
the river.** Suit isomorphism saves nothing here: Ks7d2c is rainbow, so no suit swap fixes the board (the isomorphic
build is the full tree).

| category (bytes) | f32 storage (DCFR, the default) | 16-bit storage | compact |
|---|---|---|---|
| regrets | 38.14 G (4 per entry) | 19.07 G (2) | 0.25 G flop + turn (f32) + 9.48 G river (1 per entry, 2 codes per 16-bit word) |
| strategy sums | 38.14 G (4 per entry) | 19.07 G (2) | 0 (none: the last iterate is the answer) |
| node metadata (bodies, actions, child slots, chance cards) | 1.68 G | 1.68 G + 0.29 G 16-bit bodies | 1.68 G + 0.29 G 8-bit bodies (river decisions) |
| per-node term (scratch, showdown tables, hand tables; estimate's 150 / 190 per node) | 2.18 G | 2.76 G | 2.18 G |
| **total (theta's estimate)** | **80.14 G** | **42.59 G** | **14.05 G** |

Where the 4 bytes per entry and the strategy sums can go: (a) **the sums**: the last-iterate mode of experiment E3
(`low_memory`, DCFR+) already keeps none and measured its cost (1.15-1.7x the time to 0.3 % pot); (b) **the river's
regret precision**: stored 8 bits per entry instead of 32, the rest of this section; (c) isomorphism (nothing here:
rainbow) and not storing what can be recomputed (the river is 99.35 % of the state and cannot be recomputed without
re-solving it every iteration). Storage formats tried first by emulation (`examples/mem_eval.rs`: DCFR+ last iterate
in f32, the river's regrets re-stored after every iteration in the format, with unbiased stochastic rounding;
`compact/formats_turn_srp.tsv`, theta-check's turn_srp, exploitability % of the pot):

| iteration | DCFR (f32, average) | DCFR+ last iterate f32 | 16-bit linear / row | 12-bit linear | 8-bit linear | 8-bit log (16 steps per octave) | 8-bit block float per hand |
|---|---|---|---|---|---|---|---|
| 200 | 0.106 | 0.173 | 0.171 | 0.155 | 0.156 | 0.180 | 0.167 |
| 300 | 0.049 | 0.083 | 0.082 | 0.081 | 0.095 | 0.100 | 0.134 |
| 400 | 0.097 | 0.055 | 0.058 | 0.053 | **0.492** | 0.073 | 0.063 |

8-bit linear (one scale per row) blows up (0.81 % at 350): hands far below the row's largest regret lose all
precision. A logarithmic / floating 8-bit code keeps 4 significant bits at every size and tracks f32.

### What was built (opt-in; nothing changes for existing storage)

- **`theta_postflop::fp8`** (safe code): the 8-bit code, a floating point with 4 exponent and 4 mantissa bits relative
  to one f32 scale per decision (row max -> the top code 1.875; smallest code 2^-15 of it). Encoding is branch-free
  stochastic truncation on the f32's bits (adding 19 random bits below the kept 4 mantissa bits; a carry is the next
  code), unbiased, its random bits a hash of the row and the index (same bits on any thread count; test). Decoding is
  integer arithmetic on the code (vectorises; checked against the definition with `exp2` for all 256 codes).
  **Per-hand guard**: a hand with any positive regret never comes back all zero (its largest regret keeps the
  smallest code). Without it a hand far below its row's largest regret rounded to all zeros now and then, regret
  matching then played it uniformly, and the last iterate spiked to 5.3 % of the pot (turn_srp, iteration 200; with
  the guard 0.18 %, the f32 run 0.17 %). The guard is the one rounding that is not unbiased; it only fires on hands
  that would otherwise read "no regret at all".
- **Two codes per 16-bit word** in the 16-bit storage's own `i16` row and arena (`Packed::new8`), the 8-bit body
  marked by a negative `strat_scale` (its entry count), so a decision's body keeps the 16-bit body's size: the 16-bit
  and f32 builds, their estimates and every golden are unchanged.
- **`tree::build_compact`** (like `build_without_sums`): f32 regrets on the flop and turn, 8-bit on the river, no
  strategy sums. Kernels (`fast.rs`, `variants.rs`) decode / encode through `Packed::load_regrets` / `store_regrets`;
  `Packed::load_strat` of a body without sums gives the regrets floored at 0 (the last iterate), so every reader of
  the sums (exploitability, EVs, node views, saves) reads the answer. `ActionNode::sums()` is now the one way the f64
  readers (`ev`, `values`) get a decision's sums (decoded for 16- / 8-bit bodies, the last iterate for a low-memory
  decision that is not parked; borrowed `strat_sum` otherwise, same bits). Isomorphic trees: mirrored rows are
  copied code by code (`expand_isomorphic`; test). `set_kernel_options` / `iterate_with` keep a compact game on the
  last iterate.
- **API**: `postflop_solve` `"storage": "compact"` (low_memory semantics: DCFR+ unless another clipping variant;
  CPU only), `run.estimate.storage` / `memory_bytes_compact`, the estimate from `estimate::compact_bytes`. A `.theta`
  save of a compact game holds the decoded regrets as f32; installing it recovers the codes and the scale exactly
  (`fp8::recover`: the scale candidates around max / 1.875 are tried, and a row is taken only if every value is its
  code's value times the scale), so a loaded game has the same bits (test).
  `scripts/compare_gtow.js --storage compact`.
- **Save memory**: `save::save` compressed every chunk of the file at once and held them all before writing (the
  whole file in memory: tens of GB for this tree). Now a batch of 4 x threads chunks at a time, written in order:
  the same bytes.
- Counting: `TreeCount::street_entries` (entries per street).
- Tests: `fp8::tests` (definition, exact round trip of every code, rounding between neighbours, unbiasedness, word
  packing), `compact_storage_follows_f32_last_iterate` (bytes per entry; follows the f32 last iterate on a turn spot;
  same bits on 1 thread; f64 reader agrees), `compact_storage_saves_and_loads`, `compact_storage_on_an_isomorphic_tree`,
  theta-api `compact_storage_solves_reads_and_saves` (turn and river node reads, estimate, save / load, refusals).
  Golden: only `ops_json` changes (the new `storage` argument in the schema), re-recorded.

### Accuracy (a designed change of answers, opt-in)

The contract for this mode: **exploitability is measured exactly on what is stored** (the decoded last iterate goes
through the same best-response walk as every solve), so a solve that reports reaching its target has reached it, and
every player's EV is within that exploitability of the game's value (the bound every postflop solve states). The
storage changes the path, not the certificate. What the measurements show about the path:

| spot (no ante) | f32 DCFR (default) | f32 DCFR+ last iterate (`low_memory`) | compact |
|---|---|---|---|
| theta-check turn_srp (Kh7d2c5s, pot 1000, 33/75 % + all-in), exploitability at 200 / 300 / 400 / 500 it. | 0.106 / 0.049 / 0.097 / - | 0.173 / 0.083 / 0.055 / 0.056 | 0.182 / 0.098 / 0.067 / 0.137 (0.06-0.14 from 420 on: the last iterate oscillates; f32's last iterate also swings 0.05-0.12 there) |
| flop_small (Kh7d2c, 75 % + all-in), iterations to 0.3 % (`compact/flop_small_dcfr_li_compact.tsv`) | ~123 | ~120 | ~140 |
| GTOW Ks7d2c 4h turn tree (exact, 59 decisions; `compact/gtow_turn_*`), 4 threads, to 0.2 % | 333 it., 0.169 % | - | 333 it., 0.180 % |
| same: BB root check / lead 1.7 / 4.25 % (GTOW 82.7 / 17.3 / 0.0) | 75.4 / 24.6 / 0.1 | - | 74.9 / 25.1 / 0.0 |
| same: range EV BB / BTN bb (GTOW 3.63 / 4.87) | 3.58 / 4.92 | - | 3.58 / 4.92 |
| GTOW Ks7d2c flop, `--light --lighter` tree (537,998 nodes), to 0.3 %: iterations, exploitability, OOP value (pot 610) | 283, 0.270 %, 206.44 | 333, 0.226 %, 206.81 | 383, 0.199 %, 206.82 |

On the GTOW turn tree compact and f32 agree to 0.01bb on both range EVs and 0.5 points on the root strategy, against
gaps of 0.05bb and 7 points to GTO Wizard itself. On the lighter flop the three values are within 0.06 % of the pot,
inside each solve's exploitability. The answers are not bit-identical to anything (a new storage), as designed.

A last iterate can spike for a few checks: on a small isomorphic turn toy (`compact_storage_on_an_isomorphic_tree`'s
spot) the f32 DCFR+ last iterate read 6.3 % of the pot at iteration 180 and the compact one 10.6 % at 120, each back
under 0.3 % within 30-50 iterations. Since a solve stops only at a check that measures its target, a spike costs
time, never accuracy; it is a property of the last iterate (E3 saw it on polarised toys), not of the 8-bit storage.

**Time** (lighter flop above, 11 threads, under `bench.sh lock --quiet` at 19:08, before the night window rule; to
be repeated in the window): 105.5 s f32, 134.0 s low_memory, 177.0 s compact (0.373 / 0.402 / 0.462 s per
iteration: compact costs 15 % more per iteration than low_memory for the decoding and encoding, and needed one more
check interval here). Peak RSS 2,874 / 1,582 / 632 MB.

### Does it fit in 18 GB?

**On paper, yes: 14.05 GB** by theta's estimate (80.1 GB f32, 42.6 GB 16-bit), under the 80 % of 18 GiB (15.5 GB)
the estimate calls a fit. The estimate is conservative: on the `--light` tree (2.07 M nodes) it says 2.03 GB and the
solver held 1.79-1.81 GB through its iterations (RSS sampled after every chunk; `ps`), so the full tree should hold
about 12.4 GB.

**Run end to end on this machine tonight: not yet.** The first attempt (18:54-18:55, all 11 threads,
`memory_mb` 16500) had a watchdog killing the solve when swap grew by 1 GB: other processes held 10-11 GB (4.5 GB
wired, editors, other agents' runs), only ~7 GB were free, and the solve's pages pushed swap from 6.1 to 7.3 GB in
50 s. Kevin's rule is no swap growth, so it was stopped. See the night window below for a retry.

Two findings on the way:
- `postflop_solve` with `save` (compare_gtow's default) held the whole compressed file in memory before writing
  (fixed above), and loading a `.theta` read every decision into memory first (`save::install` via `Index::all`:
  about four times a compact tree). Now `install` reads the file a batch of chunks at a time, twice (shapes first,
  nothing changed unless all match; then the numbers): `Index::batch`. Same results (the save tests, the native
  save tests of theta-api, golden_formats).
- The per-node term of the estimate (150 bytes) is an upper bound for big trees: it was fitted on K72r.

## 2. Range-table layout (FGS, enumerated preflop): analysed, not built

The access pattern (crates/theta-preflop/src/fgs.rs): every threshold search sweeps one threshold of a seat over a
window while the others stay fixed, and each evaluation reads, per later overcaller, one 14-double row of the FGS
triple table (92 MB, rows of the sorted triple `x >= y >= z`, `TripleTable::index`). Over a push or call sweep the
pair `(push, call)` changes and the overcall thresholds stay; over an overcall sweep only `z` changes. Rows for a
fixed sorted pair and varying third class are contiguous only while the third class is the smallest; once it passes
the others the row jumps to another `x` plane. A layout in the order of each sweep needs a copy per sweep kind (a
pair-major table holding every triple three times, 276 MB, more than the machine's cache by far, or the unsorted
cube, 676 MB), and the sweeps of the three kinds read in three different orders. The earlier profile
(results/speed_fgs_icm_2026-12-16) found the out-of-order core already overlapping the independent row loads of
different overcallers; the remaining cost is the sequential `acc` chain. Not built tonight: priorities 1, 3 and 4
came first, and the expected gain does not justify a 3x table without a measurement that the loads are the
bottleneck (a hardware-counter profile of L2 / SLC misses in `fast_after_call`, which `sample` does not give).

## 3. GTOpen sampling, gate 0: stop (the gate fails)

The idea (docs/research/gtopen_sampling_2026-12-17.md): value Monte Carlo showdowns on fewer of the 8 runouts while
the convergence indicator is high. Gate 0 asks whether it can pay at all: the most it can save is the runout cost, so
`mc6` with 2 runouts must take at most 0.8 of the time with 8.

`gate0/run.sh` under `scripts/bench.sh lock --quiet` (quiet at 19:06, load under 3): `mc6` (6-max 25bb, blinds
50/100, BB ante 1bb posted first from the stack (`bb_ante_first`), ChipEV, tree 2.2bb / 3x / all-in, 20M deals, every
core, `"runouts"` 8, 2, 1), 3 repeats alternating the order, fresh process each (`gate0/times.tsv`):

| runouts | wall s (3 runs) | median | CPU s median | vs 8 runouts (wall / CPU) |
|---|---|---|---|---|
| 8 | 6.54, 6.84, 7.37 | 6.84 | 62.2 | 1 |
| 2 | 5.95, 6.32, 6.84 | 6.32 | 55.4 | 0.92 / 0.89 |
| 1 | 5.99, 6.01, 5.83 | 5.99 | 53.7 | 0.88 / 0.86 |

**t(2) / t(8) = 0.92 > 0.8: stop.** Even valuing every showdown of the whole solve on 2 runouts would save 8 % of
the time (11 % of the CPU), under the ~20 % an iterative-solver change must reach; the share-then-full schedule saves
less. The runouts are a small part of a Monte Carlo deal; the walk itself is the cost. Nothing was built (as the
note predicted).

## 4. Build-level wins

TODO

## What is left

TODO
