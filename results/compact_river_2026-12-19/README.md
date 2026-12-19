# Compact storage: river rows without blocked hands, one river subtree shape per deal (2026-12-19, slot a)

Branch theta-compact-river. The two levers results/arena_storage_2026-12-18 named for the GTO Wizard-exact Ks7d2c
flop in compact (estimate 11.33 GB: regret rows 9.73 GB, 9.47 of it the 8-bit river; node metadata 1.51 GB), built
in that order, each measured. The third lever there (6-bit river codes) is not built: an accuracy question Kevin has
not approved.

**Ante structure and spots**: as results/arena_storage_2026-12-18 (`spots.json`, copied here): GTO Wizard MTTGeneral
40.125 library, 8-max, BTN opens 2.3bb, BB calls; ante 0.125bb from every player, taken from the stack (already in
the pot); 1bb = 100 chips. `river` (Ks7d2c4h9s, 45 nodes), `turn` (GTO Wizard's Ks7d2c4h turn root, 39,525 nodes),
`flop_small` (the GTO Wizard-exact Ks7d2c request with one size per street, 485,464 nodes), `flop_light`
(compare_gtow.js --light's menus, 2,071,796 nodes), `flop_full` (the request unchanged, 14,530,320 nodes; estimate
and build only).

Builds (release, fat LTO, `theta` = theta-cli; THETA_CACHE=off, THETA_TUNE=off, 11 threads):
- `base`: main 306eaaa.
- `lever1`: this branch with river sharing off (`Builder::share_rivers` defaulting to false: the river rows without
  the blocked hands only).
- `lever2`: this branch (both levers).

## What changed

1. **River rows without the hands the turn and river cards block** (`tree::Live`, `Packed::live`). A compact river
   decision's 8-bit row keeps only the hands that hold neither card dealt after the root (for a flop root the turn
   and the river card: 8.1 % of a range's hands; a turn root: the river card, 4 %; a river root: none). One `Live`
   (the left-out hands' indices) per river board and player, shared by the board's decisions (`Builder::live`).
   `Packed` spreads (decode at the front of the full row, then segments moved right in place, left-out hands 0) and
   gathers (into a thread-local row, then `fp8::encode_words` with the kept hand count), so every walk, reader, save
   and the isomorphic copies still see full `actions x hands` rows. The count gives the kept entries and words exactly
   (`TreeCount::river_kept`, `river_words`, from each player's river actions and the hands each runout keeps), so the
   8-bit arena is sized exactly and the estimate's rows are the built rows (test
   `estimate::tests::compact_river_count_matches_the_built_tree`, `memory_rows_and_metadata_match_the_built_tree`).
   The GPU reads the same rows: a table per board and player (`ltab`: kept count, each hand's kept index, the kept
   hands), `rm_li` decodes kept hands and plays a left-out hand uniformly (its regrets are 0, as on the CPU), `up8`
   encodes the kept hands' new regrets as a row of that many hands (the CPU's `store_regrets`).
   Cost: `Packed` 40 -> 48 bytes (the `Live` pointer; 16-bit bodies too).
2. **One river subtree shape per river deal** (`rivers.rs`). A compact build keeps each river deal's subtree once
   (`rivers::Shape`: the first card's subtree without rows, decisions numbered from 0) and per card a `Run` (its
   rows: one row of the 8-bit arena, depth-first, so the arena's layout is the unshared tree's; its showdown table;
   its `Live` hands) plus one scale per decision and card. Walks get every card's subtree as an ordinary subtree built
   for the visit (`Shape::instance`: the shape's nodes in an arena of their own and the card's rows copied into
   another; `rivers::retire` copies rows and scales back after a walk that changes them), through
   `ChanceNode::par_children` / `par_children_mut` / `children_iter` / `child`; a card the walk would not enter (no
   opponent reach below a decision that is not the traverser's) is not built. `ChanceNode::children` is private now:
   `children()` / `children_mut()` panic on a shared deal, so no reader can skip one silently; `built_children()`
   (empty on a shared deal) is for walks of f32 rows and sums, which shared subtrees never hold. What needs the nodes
   themselves builds the subtrees for good first: `Game::unshare_rivers` (UPI commands through theta-pio's
   `expand_for`, `lock_player_with`, `set_compression`, `expand_isomorphic`, `sync_isomorphic`, warm start, the GPU's
   flattening; afterwards every 8-bit row is copied into one arena again so the GPU wraps it without a copy) and
   `Game::unshare_along(path)` (only the deals a path goes through: theta-study's node readers and locks,
   `Engine::game_at`). `ChanceNode` 64 -> 80 bytes (the `rivers` handle; every storage: a few KB per tree, the
   f32 and 16-bit estimates' goldens moved by that). A `.theta` save builds every instance while it writes (the river metadata once more,
   transiently); install writes through instances. Safe code only: no new `unsafe`.

## Memory

### Estimates (`estimates.sh`, `raw/estimates.tsv`; `postflop_solve` `estimate_only`, compact)

| spot | base | lever 1 | lever 1 + 2 |
|---|---|---|---|
| river | 15.4 MB (rows 0.0 MB, metadata 0.0 MB) | rows 0.0 MB (-0.0 MB) | 15.4 MB (rows 0.0 MB, metadata 0.0 MB) |
| turn | 65.8 MB (rows 22.5 MB, metadata 4.1 MB) | rows 21.5 MB (-0.9 MB) | 61.1 MB (rows 21.5 MB, metadata 0.3 MB) |
| flop_small | 437.1 MB (rows 316.6 MB, metadata 49.5 MB) | rows 291.6 MB (-25.0 MB) | 367.0 MB (rows 291.6 MB, metadata 4.4 MB) |
| flop_light | 1.700 GB (rows 1.414 GB, metadata 211.2 MB) | rows 1.302 GB (-112.8 MB) | 1.390 GB (rows 1.302 GB, metadata 14.0 MB) |
| flop_full | 11.333 GB (rows 9.725 GB, metadata 1.509 GB) | rows 8.956 GB (-769.5 MB) | 9.171 GB (rows 8.956 GB, metadata 115.8 MB) |

The estimate model of the `lever1` binary is already the shared layout's (`TreeCount::meta_compact`): the lever-1 column
is base minus the rows lever 1 saves plus 8 bytes per river decision (the larger `Packed`), and the peak RSS below is
measured on the lever-1 build.

**The GTO Wizard-exact Ks7d2c flop in compact: 11.33 -> 9.17 GB** (rows 9.725 -> 8.956 GB: -0.769 GB, the kept
river entries are 91.9 % of them; node metadata 1.509 -> 0.116 GB: -1.39 GB; tables, scratch and process unchanged).
Building it (`spots::tests::build_only_memory`, `raw/build_only_lever2.txt`; the rows are mapped and untouched until
the first iteration): **0.156 GB** peak RSS in 0.2 s (before: 1.52 GB in 2.7 s, results/arena_storage_2026-12-18).

### Peak RSS of solves (`ab3.sh`, `raw/ab/runs.tsv`, medians of three)

| spot | build | estimate MB | peak RSS MB (median) | solve s (median, min-max) | exploitability % |
|---|---|---|---|---|---|
| river | base | 15.4 | 15.3 | 0.164 (0.125-0.182) | 0.0845 |
| river | lever1 | 15.4 | 14.9 | 0.150 (0.140-0.197) | 0.0845 |
| river | lever2 | 15.4 | 15.4 | 0.174 (0.153-0.203) | 0.0845 |
| turn | base | 65.8 | 65.7 | 11.279 (10.647-11.548) | 1.7923 |
| turn | lever1 | 61.1 | 67.4 | 11.680 (11.060-13.060) | 1.5299 |
| turn | lever2 | 61.1 | 65.9 | 11.435 (11.114-13.776) | 1.5299 |
| flop_small | base | 437.1 | 443.7 | 21.164 (19.122-22.776) | 29.0619 |
| flop_small | lever1 | 367.0 | 417.7 | 22.776 (20.294-23.213) | 28.9932 |
| flop_small | lever2 | 367.0 | 377.3 | 22.464 (20.697-23.546) | 28.9932 |
| flop_light | base | 1699.7 | 1706.5 | 30.025 (27.049-31.199) | 100.3396 |
| flop_light | lever1 | 1389.8 | 1602.0 | 31.837 (28.007-31.853) | 100.3019 |
| flop_light | lever2 | 1389.8 | 1401.7 | 29.938 (29.469-33.569) | 100.3019 |

Peak RSS (median of three, 11 threads): flop_light 1,706 -> 1,602 (lever 1, -104 MB) -> 1,402 MB (lever 2, -200 MB
more; -304 MB = -17.9 %); flop_small 444 -> 418 -> 377 MB (-15.0 %); the turn 65.7 / 67.4 / 65.9 MB (its rows are
22 MB, so both levers are within its noise); the river (45 nodes, no blocked hand, no deal) the same 15 MB. The
lever-2 estimate is within 0.9 % (flop_light) and 2.8 % (flop_small) of the measured peak; the turn's 61.1 MB estimate
is 7 % under (the visits' instances and the scratch are a larger share of a small tree).


## Timings

The same runs (`solve s` above). The machine was not quiet: two other agents' solves and builds kept the load at
17-32 (bench.sh's quiet wait gave up after 900 s, `raw/ab.log`; the A/B then ran under the lock with
`BENCH_NO_WAIT=1`, the three builds in a rotating order). Medians: flop_small 21.2 / 22.8 / 22.5 s, flop_light 30.0
/ 31.8 / 29.9 s; fastest of three: flop_small 19.1 / 20.3 / 20.7 s (+6 % / +8 %), flop_light 27.0 / 28.0 / 29.5 s
(+4 % / +9 %). So the levers cost at most a few percent per iteration (lever 1: the gather before each 8-bit encode
and the spread after each decode; lever 2: each visited runout's instance, its rows copied in and out), within this
load's spread; a quiet-machine A/B (`ab3.sh` under `scripts/bench.sh lock --quiet`) is still to do.

## Agreement

- **Lever 2 is bit for bit** (the instances are the unshared nodes with the same numbers, walked in the same order):
  `postflop_solve` answers of lever 1 and lever 2 the same in every field but timings and the estimate on the river,
  turn, flop_small and flop_light (`summary.sn` with `same.sn`); unit test
  `rivers::tests::shared_rivers_give_the_unshared_bits` (turn and flop roots, an isomorphic flop, DCFR+ and PCFR+
  with its per-node predictions: every f32 regret and every 8-bit code and scale, fast and f64 exploitability and
  EVs, `storage_bytes`, the same bits as the same game unshared); `shared_rivers_save_install_and_unshare_along`
  (a save of a shared game installs into a shared and an unshared game with the same bits; `unshare_along` builds
  one deal and the solve continues with the same bits); `shared_rivers_take_less_metadata` (the count against the
  built arena, which `Builder::build` asserts exactly).
- **Lever 1 is within rounding, with the reason**: a river row's encoding (its maximum, the stochastic rounding's
  seed, the per-hand guard) is taken over the kept hands only, where before the blocked hands' regrets (computed
  from values that are dropped: they never reach the decision) took part; so the 8-bit codes, and from there the
  turn and flop answers, follow another rounding path. River roots (no blocked hand) are bit for bit (`river` above:
  the same answer in every field). Exploitability after the A/B's iterations (accuracy 0.01 %, so every iteration
  runs): turn 1.7923 -> 1.5299 % (100 iterations), flop_small 29.06 -> 28.99 % (20), flop_light 100.34 -> 100.30 %
  (6): the same as the solves' own iteration-to-iteration movement; unit tests `compact_storage_follows_f32_last_iterate`
  (compact within 1.5x of f32 low memory after 200 turn iterations, the same on one thread and eleven) and
  `compact_storage_saves_and_loads` pass unchanged.
- **GPU** (`--features gpu`, Metal): the 8-bit rows without blocked hands through the `ltab` hand tables;
  `gpu_encoder_matches_the_cpu_bit_for_bit`, `gpu_compact_matches_the_cpu_kernel` (river and turn: exploitability,
  EVs and action frequencies against the CPU as before), `gpu_last_iterate_shared_matches_copies_bit_for_bit` (the
  compact turn's arena still wrapped without a copy after `unshare_rivers`, which lays the rows out in one arena
  again) pass. The GPU flattens an unshared tree: `GpuSolver::new` builds the river subtrees for good (its working
  buffers are several times the rows anyway).
- **UPI / Pio**: theta-pio's golden test (fixed UPI scripts, all five algorithms, byte for byte) passes unchanged; UPI
  never sees shared subtrees (`expand_for` unshares; f32 and 16-bit trees are never shared).
- **Goldens**: re-recorded for memory figures only (`golden_diff.txt`, below).
- **Unsafe gate**: no new `unsafe` (the instances are built with the arenas' existing safe API and copies).

## Full run of the GTO Wizard-exact flop

Not run: the estimate is 9.17 GB, over the about 8 GB this Mac gives a solver without swapping with an editor open
(results/arena_storage_2026-12-18 D: 7.5-8.2 GB at the 10:06 attempt). The run waits for the third lever (6-bit river
codes, about -2.2 GB on the kept entries: 6.9-7.0 GB) or a quieter machine with more free memory.

## Files

- Code: theta-postflop `tree.rs` (`Live`, `Packed::live`, `ChanceNode` accessors, `Builder::shared_rivers`,
  `share_rivers`, the count's `river_acts` / `river_odd` / `river_kept` / `river_words` / `meta_compact`,
  `number_decisions`), `rivers.rs` (new), `fast.rs`, `variants.rs`, `rnr.rs`, `rnr_walk.rs`, `why_walk.rs`,
  `solver.rs` (`unshare_rivers`, `unshare_along`, the f64 readers), `save.rs`, `warm.rs`, `payoff.rs`,
  `model_lock.rs`, `estimate.rs`, `gpu.rs` (the `ltab` hand tables in `rm_li` / `up8`), `arena.rs` (tests), examples;
  theta-pio (`expand_for` unshares; `children()` accessors; `pio_mem` counts a shape per card); theta-study
  (`Engine::game_at`; the estimate's `method` text); docs (theta-postflop README, USAGE, ROADMAP).
- Here: `spots.json` / `spots.sn` / `req.sn` / `mem.sh` / `same.sn` (from results/arena_storage_2026-12-18),
  `estimates.sh`, `ab3.sh`, `raw/`.
