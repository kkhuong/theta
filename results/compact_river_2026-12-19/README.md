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

## Levers on demand (2026-12-19, slot d, branch theta-compact-levers-auto)

Kevin's rule: theta is never slower on any machine than it was; memory savers are for fitting, not a default tax. A
quiet-machine A/B of the merge (`ab3.sh` under `scripts/bench.sh lock --quiet`, load 2.7 at the start, 3 reps in a
rotating order; base = a33df35 before the levers, main = 945353c with both; `raw/ab_quiet/runs.tsv`) showed main
slower in compact storage:

| spot | config | solve s median (min-max) | vs base | iterations | peak RSS MB | estimate MB | exploitability % |
|---|---|---|---|---|---|---|---|
| river | main | 0.066 (0.066-0.067) | +0.0 % | 300 | 14.7 | 15.4 | 0.0845 |
| river | base | 0.066 (0.066-0.067) |  | 300 | 14.6 | 15.4 | 0.0845 |
| turn | main | 2.973 (2.912-3.047) | +4.4 % | 100 | 65.6 | 61.1 | 1.5299 |
| turn | base | 2.847 (2.810-2.873) |  | 100 | 65.7 | 65.8 | 1.7923 |
| flop_small | main | 9.607 (9.544-9.613) | +7.7 % | 20 | 379.1 | 367.0 | 28.9932 |
| flop_small | base | 8.917 (8.853-8.961) |  | 20 | 443.2 | 437.1 | 29.0619 |
| flop_light | main | 13.617 (13.590-13.769) | +10.0 % | 6 | 1403.7 | 1389.8 | 100.3019 |
| flop_light | base | 12.374 (12.345-12.561) |  | 6 | 1707.7 | 1699.7 | 100.3396 |

### Each lever alone (`ab_levers.sh`, `raw/ab_levers/`)

One build of this branch with the levers switched per process (`THETA_COMPACT_LEVERS`: off, trim = lever 1, share =
lever 2, on = both), against base and main; quiet, 3 reps, rotating order, the four spots as above (compact,
11 threads, accuracy 0.01 % so every iteration runs, memory_mb 12000). The estimate column of this build is the
levers-on estimate whatever the switch (the switch only changed the build); the peak RSS is each layout's.

| spot | config | solve s median (min-max) | vs base | iterations | peak RSS MB | estimate MB | exploitability % |
|---|---|---|---|---|---|---|---|
| river | off | 0.066 (0.066-0.067) | +0.0 % | 300 | 15.2 | 15.4 | 0.0845 |
| river | trim | 0.066 (0.066-0.066) | +0.0 % | 300 | 14.7 | 15.4 | 0.0845 |
| river | share | 0.066 (0.066-0.066) | +0.0 % | 300 | 15.0 | 15.4 | 0.0845 |
| river | on | 0.066 (0.066-0.066) | +0.0 % | 300 | 14.6 | 15.4 | 0.0845 |
| river | main | 0.066 (0.066-0.066) | +0.0 % | 300 | 14.6 | 15.4 | 0.0845 |
| river | base | 0.066 (0.066-0.066) |  | 300 | 15.2 | 15.4 | 0.0845 |
| turn | off | 2.835 (2.828-2.865) | -0.6 % | 100 | 65.7 | 61.1 | 1.7923 |
| turn | trim | 2.832 (2.819-2.984) | -0.7 % | 100 | 65.7 | 61.1 | 1.5299 |
| turn | share | 2.938 (2.934-2.941) | +3.0 % | 100 | 69.5 | 61.1 | 1.7923 |
| turn | on | 2.932 (2.911-2.952) | +2.8 % | 100 | 65.7 | 61.1 | 1.5299 |
| turn | main | 2.921 (2.915-2.941) | +2.4 % | 100 | 65.2 | 61.1 | 1.5299 |
| turn | base | 2.852 (2.805-2.866) |  | 100 | 66.6 | 65.8 | 1.7923 |
| flop_small | off | 8.875 (8.871-8.968) | +0.4 % | 20 | 443.9 | 367.0 | 29.0619 |
| flop_small | trim | 9.411 (9.338-9.477) | +6.4 % | 20 | 419.1 | 367.0 | 28.9932 |
| flop_small | share | 9.085 (9.082-9.115) | +2.7 % | 20 | 401.6 | 367.0 | 29.0619 |
| flop_small | on | 9.564 (9.504-9.675) | +8.2 % | 20 | 380.4 | 367.0 | 28.9932 |
| flop_small | main | 9.546 (9.510-9.724) | +8.0 % | 20 | 379.0 | 367.0 | 28.9932 |
| flop_small | base | 8.842 (8.836-8.926) |  | 20 | 442.0 | 437.1 | 29.0619 |
| flop_light | off | 12.385 (12.341-12.450) | +0.1 % | 6 | 1714.5 | 1389.8 | 100.3396 |
| flop_light | trim | 13.229 (13.114-13.352) | +7.0 % | 6 | 1603.6 | 1389.8 | 100.3019 |
| flop_light | share | 12.801 (12.744-12.872) | +3.5 % | 6 | 1516.2 | 1389.8 | 100.3396 |
| flop_light | on | 13.623 (13.517-13.645) | +10.2 % | 6 | 1403.4 | 1389.8 | 100.3019 |
| flop_light | main | 13.596 (13.596-13.604) | +9.9 % | 6 | 1402.8 | 1389.8 | 100.3019 |
| flop_light | base | 12.367 (12.360-12.382) |  | 6 | 1706.0 | 1699.7 | 100.3396 |

- **off is base** (within 0.6 %, same answers bit for bit: exploitability 1.7923 / 29.0619 / 100.3396, and base's
  peak RSS); so the cost is the levers', not their bookkeeping (`Packed` 48 bytes, `ChanceNode` 80).
- **trim (lever 1)**: +6.4 % flop_small, +7.0 % flop_light (the gather before each 8-bit encode, the spread after each
  decode); the turn 0 % (4 % of its river hands left out). Saves 25 MB (flop_small) / 110 MB (flop_light) of RSS.
- **share (lever 2)**: +2.7 % / +3.5 % on flops, +3.0 % on the turn (each visited runout's instance built and its rows
  copied in and out). Saves 42 / 198 MB, more than trim at half its cost.
- **both**: +8.2 % / +10.2 % (flops), +2.8 % (turn): the sum.

### Time to accuracy (`tta.sh`, `raw/tta/`, `raw/tta_fine/`)

Does lever 1's lower exploitability per iteration (turn 1.53 vs 1.79 % at 100 iterations) reach a target sooner?
The turn to 1.0 % and flop_small to 1.5 % (postflop_report's accuracy), max 3000 iterations, the solve's own checks
(default cadence, spike guard on), 3 reps:

| spot | config | solve s median (min-max) | vs off | iterations | peak RSS MB | estimate MB | exploitability % |
|---|---|---|---|---|---|---|---|
| turn | trim | 3.989 (3.981-4.048) | -0.1 % | 150 | 64.2 | 61.1 | 0.8640 |
| turn | share | 4.153 (4.145-4.187) | +4.0 % | 150 | 64.9 | 61.1 | 0.7778 |
| turn | on | 4.152 (4.137-4.357) | +4.0 % | 150 | 65.3 | 61.1 | 0.8640 |
| turn | off | 3.994 (3.987-4.006) |  | 150 | 66.1 | 61.1 | 0.7778 |
| flop_small | trim | 41.774 (41.670-41.808) | +4.8 % | 96 | 423.3 | 367.0 | 1.3663 |
| flop_small | share | 40.820 (40.805-40.950) | +2.4 % | 96 | 404.4 | 367.0 | 1.4356 |
| flop_small | on | 42.599 (42.578-42.787) | +6.9 % | 96 | 380.0 | 367.0 | 1.3663 |
| flop_small | off | 39.846 (39.780-39.922) |  | 96 | 447.1 | 367.0 | 1.4356 |

Every configuration stops at the same check (turn 150 iterations, flop_small 96), so the time is each layout's cost
per iteration: trim 0 % / +4.8 %, both +4 % / +6.9 %. With a check every 2 iterations (`check_every` 2, one rep each,
`raw/tta_fine/runs.tsv`): the turn reaches 1.0 % at iteration 122 both ways (5.06 s off, 5.24 s trim), flop_small
1.5 % at 94 (off, 58.6 s) and 92 (trim, 62.0 s): 2 % fewer iterations, 6 % more time. **Lever 1 is not faster to a
given accuracy**: its per-iteration difference is rounding noise of the same size either way, its per-iteration cost
is not. So it does not stay on.

### The choice (`spots::storage::choose_levers`)

A compact solve takes the levers only when it needs them: **off** when the compact estimate without them fits the
memory limit (`memory_mb`, else `THETA_MEMORY_MB`, else the memory available: the same limit the storage choice
uses), else the first of **share**, **trim**, **on** (cheapest in time first, `LEVER_ORDER`) whose estimate fits,
else **on** (the smallest; the solve is then refused as before, the message naming the levers). trim alone comes after
share because it saves less for more time; it is picked only if a tree's numbers ever make it fit where share does not.
`THETA_COMPACT_LEVERS` (`off`, `trim`, `share`, `on`; `auto`) forces a set (measurements). Storage auto still tries
f32, then 16-bit, then compact; compact fits when its best set fits.

- The estimate is the chosen layout's: `Estimate::bytes_compact_levers` (and the isomorphic one) for all four sets
  from the same count (`estimate::Storage::Compact(levers)`; rows: `TreeCount::river_words_full` without trim,
  `river_words` with it; metadata: `meta_bytes` plus a `Packed` per river decision without share, `meta_compact` with
  it). `run.estimate` has `compact_levers` (`off`, `share`, `trim`, `on`), `compact_levers_reason`, and
  `memory_bytes` / `memory_parts` of that set; the method text says the levers apply only when needed.
- The build: `tree::build_compact_with(levers, ..)` (`build_compact` alone: off; `Builder::levers`);
  `Game::compact_levers` reads a built tree's. Isomorphic expansion keeps the tree's trim.
- Saves hold full f32 rows, so they install across levers both ways (test `rivers::tests::saves_load_across_the_levers`:
  on -> off the same codes and answer, off -> on the same answer); a load goes through the same choice with the
  saved request's limit (or the machine's).
- Tests: `spots::storage::tests::levers_follow_the_fit`, `spots::tests::compact_levers_follow_the_memory_limit` (a turn
  through `postflop_solve`: off with room, a set that fits between, on at the levers-on estimate, the built tree's
  levers, the refusal), theta-postflop's estimate tests for all four sets against the built trees, the compact tests
  in `fast.rs` with the levers off and on, lever 2's bit-for-bit tests (`rivers.rs`, now opting into the levers).

### The A/B after (`raw/ab_auto/`, `raw/ab_auto_limit/`)

base, this branch (auto) and main, quiet, 3 reps, rotating order; the compact cases as above plus f32 on the turn and
flop_small (full storage never had levers, checked anyway):

| spot | config | solve s median (min-max) | vs base | iterations | peak RSS MB | estimate MB | exploitability % |
|---|---|---|---|---|---|---|---|
| river | auto | 0.066 (0.066-0.066) | +0.0 % | 300 | 14.3 | 15.4 | 0.0845 |
| river | main | 0.066 (0.065-0.066) | +0.0 % | 300 | 14.5 | 15.4 | 0.0845 |
| river | base | 0.066 (0.066-0.067) |  | 300 | 14.6 | 15.4 | 0.0845 |
| turn | auto | 2.819 (2.814-2.826) | -0.0 % | 100 | 65.6 | 65.9 | 1.7923 |
| turn | main | 2.975 (2.916-3.117) | +5.5 % | 100 | 65.0 | 61.1 | 1.5299 |
| turn | base | 2.820 (2.815-2.835) |  | 100 | 65.3 | 65.8 | 1.7923 |
| flop_small | auto | 8.866 (8.864-8.954) | -0.2 % | 20 | 445.6 | 438.4 | 29.0619 |
| flop_small | main | 9.532 (9.523-9.607) | +7.3 % | 20 | 378.0 | 367.0 | 28.9932 |
| flop_small | base | 8.882 (8.841-8.896) |  | 20 | 440.8 | 437.1 | 29.0619 |
| flop_light | auto | 12.414 (12.407-12.422) | +0.4 % | 6 | 1714.9 | 1705.1 | 100.3396 |
| flop_light | main | 13.695 (13.623-13.836) | +10.7 % | 6 | 1403.2 | 1389.8 | 100.3019 |
| flop_light | base | 12.367 (12.324-12.382) |  | 6 | 1706.7 | 1699.7 | 100.3396 |
| turn (f32) | auto | 2.012 (2.004-2.047) | +0.6 % | 100 | 218.0 | 219.3 | 0.6822 |
| turn (f32) | main | 2.007 (2.001-2.010) | +0.4 % | 100 | 218.6 | 219.3 | 0.6822 |
| turn (f32) | base | 2.000 (1.995-2.030) |  | 100 | 219.1 | 219.3 | 0.6822 |
| flop_small (f32) | auto | 6.610 (6.576-6.641) | +0.4 % | 20 | 2598.8 | 2593.3 | 17.9810 |
| flop_small (f32) | main | 6.638 (6.578-6.673) | +0.8 % | 20 | 2599.1 | 2593.3 | 17.9810 |
| flop_small (f32) | base | 6.583 (6.564-6.589) |  | 20 | 2598.0 | 2593.3 | 17.9810 |

Every fitting case runs off and matches base: the turn -0.0 %, flop_small -0.2 %, flop_light +0.4 % (12.41 vs 12.37 s;
the min-max ranges 12.41-12.42 and 12.32-12.38 just miss each other: the larger node structs, under bench.sh's 3 %
bar), f32 +0.4 / +0.6 %; the answers are base's bit for bit (the same exploitability in every case) and the peak RSS
is base's (+8 MB on flop_light: `Packed` and `ChanceNode` grew). main stays 5-11 % slower in compact.

**Forced over the limit** (flop_light, `memory_mb` 1550 and 1450 against the 1705 MB estimate without levers):

| spot | config | solve s median (min-max) | vs auto1550 | iterations | peak RSS MB | estimate MB | exploitability % |
|---|---|---|---|---|---|---|---|
| flop_light | auto1450 | 13.562 (13.555-13.709) | +5.8 % | 6 | 1403.9 | 1389.8 | 100.3019 |
| flop_light | auto1550 | 12.815 (12.795-12.868) |  | 6 | 1512.8 | 1502.1 | 100.3396 |

1550 MB: share (estimate 1502 MB, measured 1513 MB; 12.82 s, +3.2 % over auto's 12.41 s without levers); 1450 MB: on
(estimate 1390 MB, measured 1404 MB; 13.56 s, +9.2 %). Both fit their limit and report the choice:
`compact_levers` `share` "share: 1705 MB without them is over the 1550 MB memory limit; 1502 MB with them fits",
`on` "on: 1705 MB without them is over the 1450 MB memory limit; 1390 MB with them fits".

Files: `ab_levers.sh` (the A/B with per-process levers), `tta.sh` (time to accuracy), `levers_table.sn` (the tables).

Goldens: re-recorded for the estimate's `method` text only (it now says the levers apply only when needed): 11
theta-api cases and the CLI's `postflop_solve_json`; every other field identical (checked field by field). Tests:
`scripts/test-affected.sh` (873 tests) passes with them; check-docs and `check-arch.sh --strict` pass.
