# Arena storage and smaller node metadata (2026-12-18, slot a, branch theta-arena-storage)

docs/ROADMAP.md, "Next three" (decided 2026-12-18), item 3: one arena per tree for the regrets and strategy sums in
depth-first order, and the compact tree's node metadata (1.68 GB of its 14.05 GB estimate on the GTO Wizard-exact
Ks7d2c flop) and per-node term (2.18 GB) shrunk; the owner approved the same day that the recorded `memory_bytes` goldens
change. A related fix as its own commit: theta's macOS `available_memory`.

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS, shared with other agents (a Docker Linux test and other slots'
builds ran by day). Base = main eb8fb3e; new = this branch. Release builds (fat LTO), `THETA_CACHE=off`,
`THETA_TUNE=off`, 11 threads unless stated.

**Ante structure and spots** (`spots.sn` -> `spots.json`): GTO Wizard MTTGeneral 40.125 library, 8-max, BTN opens
2.3bb, BB calls; ante 0.125bb from every player, taken from the stack (already in the pot); chips: 1bb = 100.
- `river`: Ks7d2c4h9s, the turn-root ranges of GTO Wizard's Ks7d2c4h (results/warm_start_2026-12-18/turn_requests.json),
  the turn checked through (pot 850, 3650 behind), GTO Wizard's river menus (BB 20 % and all-in, BTN 50.59 % and
  all-in, raises by level): 45 nodes, 568 / 594 hands.
- `turn`: GTO Wizard's Ks7d2c4h turn root as compare_gtow.js --turn sends it (turn and river menus, cap 4, min-raise,
  all-in threshold 0.65 on the turn): 39,525 nodes, 597 / 625 hands.
- `flop_small`: the GTO Wizard-exact Ks7d2c flop request (results/compact_accuracy_2026-12-18/gtow_request_postflop_solve.json)
  with one bet size per street for each player (32.79 % flop, 50 % turn and river), raises all-in only, no leads:
  485,464 nodes, 815 / 639 hands.
- `flop_light`: that request with compare_gtow.js --light's menus (the first bet and raise size of each list plus
  all-in on every street): 2,071,796 nodes.
- `flop_full`: the request unchanged: 14,530,320 nodes (estimates and a build-only measurement; never solved here).

## A. What was already arena-backed, and what was left

Already done before this item (so the plan in results/pf_perf_2026-12-15, "Not done", was carried out by later
streams, not by this one):
- **Regret and strategy-sum rows** (stream W31, results/layout_2026-12-15): f32 rows and the 16-bit pair are rows of
  one arena per kind and tree (`theta_postflop::arena`), depth-first, sized from the exact count, mapped from the OS;
  the GPU wraps the same arenas without a copy. K72r peak 5.43 -> 4.73 GB (the plan's -416 MB / -8 % and more: the
  allocator's rounding and headers); UPI output byte-identical (golden test `crates/theta-pio/tests/golden.rs`, which
  reads every row through the same action-major slice, Pio's per-node shape: no accessor or translation copy needed).
- **Node metadata** (stream W33, results/memory2_2026-12-15): bodies, child lists, action lists, chance cards in one
  more arena per tree; the 16-bit body (`Packed`) right after its decision's body (refactor phase 3).
- **Compact storage** (speed pass 2026-12-17): its 8-bit river words are an `Arena<i16>`, its f32 rows an `Arena<f32>`,
  its 8-bit bodies in the node arena. Low memory and `set_compression` rebuild whole arenas in the same order.
- **Parallel writes**: every row is a unique handle owned by its decision; the walks split a node's children with
  `par_iter_mut` / `split_at_mut` (safe code), so the arena needs no raw-pointer parallel writes and this item added
  no such `unsafe`. What changed in `unsafe` is the handles' address computation (block base + 32-bit offset),
  through the unsafe gate; the new shared list (below) is safe code (an `Arc<[T]>`).

Not in an arena (unchanged): each river board's showdown table (`Arc<Showdown>`, 28 MB on the full flop), a
decision's rare settings (`NodeExtra`, heap, `None` on almost every decision), theta-pio's Pio state beside the tree
(only when UPI commands or Pio walks use it), the GPU's working buffers, the walk's scratch pools.

What was left, and done here: the handles themselves (24 bytes per row or list, two rows and two lists per decision
and two more rows in a 16-bit or 8-bit body), one action list per decision although a tree has few distinct menus,
and an estimate whose per-node term (150 bytes) had nothing to do with nodes.

## B. What changed

1. **Rows and lists 16 bytes** (`arena::Row`, `arena::Seq`): the block or chunk they keep alive, a 32-bit offset and a
   32-bit length (a pointer, a `usize` length and the block before: 24). The address is the base plus the offset. A
   row block holds at most 2^32 entries (`MAX_BLOCK`) and a metadata chunk 4 GB (`MAX_CHUNK`): an arena larger than
   that takes further blocks, each the rest of the exact count (the full flop's 8-bit words: 4.7 G, two blocks); a
   row never crosses a block. `ActionNode` 168 -> 136 bytes, `ChanceNode` 88 -> 64, `Packed` 56 -> 40.
2. **One action list per distinct menu** (`arena::SharedSeq`: an `Arc<[Action]>`, immutable, `clone` is another
   handle; safe code, so no new `unsafe`: a first version kept the lists in the node arena behind an unsafe slice,
   which no A/B could justify over the `Arc`): the builder keeps the lists it made by menu and every decision with
   that menu holds the same one; they are on the heap, outside the node arena and its count. The 13.1 M actions of
   the full flop took 210 MB; its distinct menus take a few kilobytes. `ActionNode::actions` is a `SharedSeq<Action>` (readers unchanged: it derefs
   to `&[Action]`; two theta-pio tests that truncated a node's actions now assign a shorter list).
3. **Scratch pools by size class** (theta-postflop `fast.rs`): one free list per power of two of the length instead
   of one for all sizes, where a decision's row took a chance node's `cards x hands` vector and kept it, so every
   pooled vector grew to the largest size. Contents stay stale (every user overwrites all of them): same bits.
4. **One rayon pool per solve call** (theta-study `spots/engine.rs`): `postflop_solve` built a new 11-thread pool for
   every chunk of iterations and every exploitability check (155 threads in a 60-iteration turn solve), whose scratch
   and allocator heaps warmed up again while the old threads wound down; now one pool per call (`release_pool` at
   its end, so an open session holds no threads between calls).
5. **The memory estimate by part** (`estimate::memory`, `Estimate::bytes_low_memory`, `run.estimate.memory_parts`):
   rows (exact per storage) + node metadata (exact, with the packed bodies) + one showdown table per river board +
   2 KB per thread and hand of the larger range (256 bytes on a river) + 13 MB (23 MB for a tree that deals cards) +
   2 bytes per node, the last three measured below. It replaces 150 bytes per node (190 with 16-bit storage) + 8 MB.
   `low_memory`'s figure is its own now (it was 16-bit storage's).
6. **macOS `available_memory`** (own commit): free (with speculative) + purgeable + the file-backed pages above
   `vm.vm_page_filecache_min` (section D).

## Memory

### The GTO Wizard-exact Ks7d2c flop in compact

| | before (main eb8fb3e) | after |
|---|---|---|
| estimate (`estimate_only`) | 13,884,853,088 B = 13.88 GB | 11,333,503,456 B = **11.33 GB** |
| regret rows | 9.73 GB | 9.73 GB (river 8-bit codes 9.47 GB, flop and turn f32 0.25 GB) |
| node metadata (bodies, child slots, actions, chance cards, 8-bit bodies) | 1.97 GB | 1.51 GB (decision bodies 0.72, child slots 0.58, 8-bit bodies 0.21, actions and chance cards < 0.01) |
| per-node term / tables + scratch + process | 2.18 GB (150 B x 14.5 M nodes) | 0.10 GB (showdown tables 28 MB for 1,176 river boards, scratch 18 MB, process 53 MB) |
| measured: building the tree (resident: metadata, tables, process; the rows are mapped, untouched until the first iteration) | | **1.52 GB** RSS in 2.7 s (`spots::tests::build_only_memory`, request `gtow_full_compact_build.json`): the estimate's metadata + tables say 1.54 |

So a full run needs about 11.3 GB resident: 9.73 GB of it are the 8-bit river regrets (one byte per entry, 9.47 G
entries). It still does not fit in the 8-9 GB this Mac gives a solver with an editor and Claude Code open (7.5 GB at
10:06; the honest available figure says 3.3-4.9 GB in that state). The next levers, all on the rows or the river
subtrees, none built here:
- **Hands a card blocks**: a river decision's row holds every hand of the acting player, but hands holding the turn or
  the river card never reach it: about 8 % of the river entries (each card is in about 4 % of a range's hands), -0.76
  GB. Needs a hand list per river board (the walk, the showdown sweep, the GPU, saves and node reads map hands
  through it).
- **One river subtree shape per runout**: under a turn line every river card's subtree is the same tree (menus, pots)
  with its own rows and showdown table; storing the shape once and per card only its rows' base and scales would take
  the river's metadata (about 1.45 of the 1.51 GB) to tens of MB. Needs a node kind every walk understands (the flat
  tree W33 deferred); it is also what a subtree-major GPU kernel wants (a river subtree's rows are already contiguous).
- **Fewer river bits**: 6-bit codes would save 2.4 GB; accuracy first by emulation (`examples/mem_eval.rs`: 8-bit
  linear failed, the 8-bit float code passed).
- Small ones: an 8-bit body of 24 bytes instead of 40 (-84 MB), terminals without their (constant) `pot` (Node 40 ->
  32 bytes, -116 MB).
Together the first two give about 9.1 GB, with 6-bit codes about 6.9 GB.

### Per storage, river / turn / flop (peak RSS vs estimate)

Medians of three, base and new alternating: pending (the night window's run, `night.sh`, writes them here).

Day runs (one each, `raw/matrix_day.tsv`, base vs new with the layout and pools but the old estimate) agree; the
answers are identical in every case (below).

Threads (`raw/threads_day.tsv`, new build, 1 to 11 threads): the peak grows by 1.25-1.8 MB per thread (turn compact
52.8 -> 65.3 MB, flop_small compact 424 -> 442 MB, flop_light compact 1,690 -> 1,705 MB), i.e. 1.8-2.2 KB per thread
and hand of the larger range: the estimate's scratch term. Before the pool changes the turn grew 11.6 MB per thread
and with iterations (compact turn, 11 threads: 100 MB after 20 iterations, 172 MB after 120; 1 thread: 50-56 MB).

K72r (`pf_mem flop_srp20`, theta-check's benchmark tree, 1.58 M nodes): node metadata 172.1 -> 133.0 MB (bodies 89.7
-> 72.6, actions 21.9 -> 0.0, children 60.3, chance cards 0.1); regrets and sums 4,196 MB unchanged.

## Timings

Pending: `night.sh` in the night window (scripts/bench.sh ab on theta's postflop cases and ab_spots.sh on the spots
above, three repeats each, under the benchmark lock).

## Agreement

- **CPU, every storage**: `postflop_solve` base vs new on river, turn, flop_small (f32, 16bit, low_memory, compact)
  and flop_light (compact): every answer field the same bit for bit (`same.sn`: game values, best responses,
  exploitability, root strategies and hand values; only timings and the estimate differ) — summation order unchanged
  (the layout moves handles and lists only; the pools hand out stale scratch that every user overwrites).
- **GPU** (`--features gpu` builds, `device: "gpu"`): river and turn in f32, low_memory and compact: the same bit for
  bit base vs new; `gpu::tests::*` (10, incl. `shared_arenas_match_copies_bit_for_bit`, `gpu_compact_matches_the_cpu_kernel`,
  `gpu_last_iterate_shared_matches_copies_bit_for_bit`) pass.
- **UPI**: theta-pio's golden test (fixed scripts under all five algorithms, byte for byte) passes unchanged.
- **Unsafe gate**: `safety/unsafe_sites.toml` updated (the changed handle sites, 23 -> 21: no more boxed-slice
  `Seq`; 161 sites in all, 163 before); Miri and AddressSanitizer on the arena module pass
  (`scripts/unsafe-checks.sh --no-kani crates/theta-postflop/src/arena.rs`); the random-operation differential test
  now also shares, clones and drops `SharedSeq`s and uses arenas of small blocks; new tests
  `an_arena_past_one_block_takes_the_rest_in_further_blocks`, `shared_lists_are_read_through_every_handle`,
  `estimate::tests::memory_rows_and_metadata_match_the_built_tree`; `checked_handles_have_the_arena_sizes` (16 bytes
  each, the safe variant's `Box<[T]>` / `Arc<[T]>` the same).
- **Goldens**: re-recorded for memory figures only (the owner's approval). `golden_diff.txt` lists every changed leaf of
  the 12 theta-api goldens: `memory_bytes`, `memory_bytes_compressed`, `memory_bytes_full_tree`, the new
  `memory_parts`, `method` (the memory model's description), `storage_reason` and two texts with their MB figures,
  and the multiway estimate's `bytes` / `memory_mb` (its node lists are the same 16-byte handles); theta-cli's
  `postflop_solve_json` the same keys, `ops_json` the `estimate_only` description (memory_parts), and
  docs/operations.md regenerated. Nothing else changed.

## D. macOS available memory and the default memory limit

Before: theta_runtime counted free + purgeable + every file-backed page; theta-pio's `show_memory` (which
`postflop_solve` reports as `available_memory`) took `kern.memorystatus_level` x RAM ("memory free percentage", 70-75
% here): 7.1 and 13.7 GB at 10:06 (fullrun_2026-12-18_1006/vm_before.txt). A first fix (commit 956c36a, the morning)
counted only what comes without compressing anything (free + purgeable + file cache above `vm.vm_page_filecache_min`:
3.3 GB at 10:06) and kept the default limit at half of it: 1.6-1.9 GB on this Mac, so `auto` took 16-bit or compact
for trees that fit (the coordinator's follow-up, our rule: never sacrifice performance; compressing other
programs' idle pages is fine, growing swap is not).

Now (`sysinfo::mac_available`, theta_runtime and theta-pio's macOS `show_memory`): free (with speculative) + purgeable
+ the file cache above the floor + the other inactive pages x (1 - 1/r), r the compressor's ratio capped at 2, as far
as the compressor stays under 40 % of the RAM in core; and the **default limit is the whole of it** (all OSes; Linux
`MemAvailable` and Windows `ullAvailPhys` keep their formulas, which are "without swapping" figures too, so the old
halving was the same extra margin there). Calibrated by growing an incompressible allocation in 256 MB steps until the
machine swapped (`grow.sn`, `grow/run*.txt`; a constant fill was useless: the compressor folded 11.8 GB of it away,
`grow/run1_constant_fill_invalid.txt`):

| moment | compressor in core | figure | obtained before swap grew |
|---|---|---|---|
| 10:06 (the full-run attempt) | 6 % of RAM | 5.8 GB | 7.5-8.2 GB (the solve's RSS) |
| 14:05 | 44 % | 0.12 GB | 0.26 GB |
| 14:15 | 12 % | 3.6 GB | 1.8 GB, other slots' suites growing at the same time (the compressor took 6.5 GB) |
| 14:36 | 9 % | 5.4 GB | 5.1 GB (swap began with the compressor at 43 % of RAM) |

Pages compressed to make room went at 1.3-1.5x, not the compressor's overall 6-7x, hence the cap at 2; the figure is a
snapshot (other programs grow too), not a reservation.

Default limit and `auto` at 14:52 (`grow/limits_final.txt`, `limits.sh`, no `memory_mb` / `THETA_MEMORY_MB`):

| build | default limit | K72 flop (f32 4.6 GB) | one-size GTO Wizard flop (f32 2.6 GB) | light GTO Wizard flop (f32 11.4, 16-bit 5.9 GB) | GTO Wizard turn |
|---|---|---|---|---|---|
| before (main eb8fb3e: half of free + purgeable + all file cache) | 3.52 GB | 16bit | f32 | compact | f32 |
| the morning's fix (half of the strict figure) | 1.89 GB | compact | 16bit | compact | f32 |
| now (all of the without-swap figure) | 5.59 GB | **f32** | f32 | compact | f32 |

`auto` takes f32 whenever the f32 estimate fits the limit (the estimate is within 2 % of the peak). Under a full test suite
the figure can drop to a few hundred MB for a moment (two integrate gates failed 6-8 Monte Carlo tests on limits of
16-382 MB), so the default limit is at least the RAM / 8 (2.25 GB here; `resources::MEMORY_FLOOR_DIVISOR`): a 400 MB
tree always fits on an 18 GB Mac. Tests run with `THETA_MEMORY_MB=4096` anyway (main 812c076, `.cargo/config.toml`), so they do not depend on the machine. `theta tune` keeps its own cap of half the available memory per calibration spot.

## Files

- Code (follow-up branch theta-avail-limit: theta-runtime `sysinfo.rs`, `os.rs`, `resources.rs`; the limit's texts):
  theta-postflop `arena.rs`, `arena_checked.rs`, `tree.rs`, `fast.rs`, `estimate.rs`, `examples/pf_mem.rs`;
  theta-study `spots.rs`, `spots/engine.rs`, `spots/exploit.rs`; theta-pio `os.rs`, `Cargo.toml`, a test;
  theta-runtime `os.rs`, `sysinfo.rs`; `safety/unsafe_sites.toml`; goldens; docs (USAGE, PLATFORMS, MERGE, ROADMAP,
  reference/solver.md, operations.md, theta-postflop README).
- Here: `spots.sn` / `spots.json`, `req.sn` (one request), `mem.sh` (one process under `/usr/bin/time -l` with a
  no-swap watchdog), `matrix.sh`, `ab_spots.sh` + `summary.sn` (the A/B and its medians), `same.sn` (answers bit
  for bit), `golden_diff.sn` / `golden_diff.txt`, `gtow_full_compact_build.json`, `raw/` (every run).
