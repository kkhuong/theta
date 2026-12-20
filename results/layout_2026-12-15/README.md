# theta's own postflop memory layout, 2026-12-15 (stream W31 "layout", stage 1)

Kevin's direction (2026-12-15): "We prioritize correctness and efficiency. Theta is a separate product and should not
look like HRC or Pio, just that we need compatibility." theta's engine gets its own memory layout; Pio compatibility
translates at the edge. "We might run a lot of sims." Portable: x86_64 and aarch64, Linux, Windows, macOS.

Stage 1 (this folder): the arena layout, the GPU on the same memory, and the Pio boundary. Stage 2 (moving the Pio
walks out of the engine) was dropped from this stream by Kevin's scope change: it becomes part of the architecture
refactor with a dedicated Pio compatibility crate (notes for it at the end).

Branch `worktree-agent-ab7126468de875714`, from origin/main 61401b9. Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS,
shared with other agents. Every timing ran under the benchmark lock (`/Users/kkhuong/Code/.bench_lock`) in a quiet
window (`quiet.sh`: no rustc, 1-minute load under 3), fresh processes, medians of 3, all 11 threads unless stated.
Release builds (fat LTO). **No ante anywhere**: postflop trees, the pot is dead money at the root.

## What changed

1. **One arena per tree** (`crates/theta-postflop/src/arena.rs`). Regrets and strategy sums (and the 16-bit pair)
   are rows of two arenas, one allocation each, sized from `Builder::count` (exact). The builder hands rows out in
   depth-first pre-order (a decision, then its subtree), so a subtree is one contiguous stretch and a decision's regret
   row and sum row are at the same offset of the two arenas. A row (`Row<T>`) is a slice handle that keeps its arena
   alive and derefs to `[T]`: every reader and walk (fast kernel, CFR variants, best response, exploitability,
   theta-api reads, saves, locks, the Pio walks, theta-upi) uses it unchanged, with the same arithmetic order, so the
   same bits. Storage replacements keep the layout: `set_compression` both ways and the low-memory mode's sums build
   whole new arenas in the same order; `expand_isomorphic` and `save::install` copy into the built rows.
2. **Arenas are mapped from the OS** (`mmap` / `munmap` on Unix, the system heap on Windows) from 1 MiB up, returned to
   the OS when the tree is dropped. The first version took them from the global allocator: one solve was smaller, but
   a run of solves was not (13-flop report peak 1.49 GB with mimalloc, the product binary's allocator, vs 1.21 GB
   before), because the allocator kept each freed arena and the next flop's arena, of another size, could not reuse it
   (per-node vectors were reused). The system malloc was worse (2.8 GB: macOS caches large frees too). Mapping from the
   OS fixed it (1.15 GB). The only platform code is that `mmap` pair (`libc`, every Unix).
3. **The GPU shares the arenas** (`gpu.rs`): the Metal regret and strategy-sum buffers wrap the game's own arena
   blocks (`newBufferWithBytesNoCopy`; page-aligned whole pages), each decision's offset is its arena offset. No
   copy in or out; bit-identical to the copied path (`GpuSolver::new_with_copies`, test
   `shared_arenas_match_copies_bit_for_bit`). theta-api runs the GPU iterations under the game's lock (the GPU now
   writes the game's memory).
4. **The Pio boundary needs no translation copy.** Pio compatibility (theta-upi's UPI commands, `.cfr` read / write,
   the Pio walks) reads each decision through the same row; its action-major shape is Pio's per-node layout. So the
   "materialized view" is the row itself: nothing is copied at the boundary, and UPI output is byte-identical (golden
   test below). W29's `materialize()` design (arena -> per-node `Vec`s) is not needed.
5. `.theta` format unchanged (version 1): saves write each decision's row and installs fill the built rows, so old
   files load as before.

## Results

Labels: `base` = 61401b9 (per-node vectors); `arena` = commit 2deac05 (arena from the global allocator); `arena2` =
large blocks from the system malloc (not committed); `arena3` = the committed layout (OS-mapped). `base2` = base run
again in the same window as arena3's small cases. Raw lines in `raw/` (one per process: the program's JSON, then wall,
user, sys seconds and peak RSS bytes).

Final: base (61401b9) vs arena3 (the committed layout). Wall = the program's own solve time where it reports one
(k72r, turn, river, play: build + solve), else the process's wall time; CPU = user + sys; RSS in MiB. The small
cases' base column is `base2` (base run again in arena3's window, interleaved).

| benchmark | base: wall s / CPU s / peak RSS MiB (n) | arena3: wall s / CPU s / peak RSS MiB (n) | change |
|---|---|---|---|
| k72r | 113.243 / 1161.66 / 5177 (3) | 110.416 / 1144.95 / 4507 (3) | wall -2.5 %, CPU -1.4 %, RSS -12.9 % |
| report (13 flops) | 71.430 / 570.33 / 1153 (3) | 68.880 / 555.15 / 1097 (3) | wall -3.6 %, CPU -2.7 %, RSS -4.9 % |
| turn | 0.275 / 2.87 / 38 (3) | 0.271 / 2.85 / 35 (3) | wall -1.5 %, CPU -0.7 %, RSS -8.9 % |
| river | 0.005 / 0.00 / 3 (3) | 0.005 / 0.00 / 3 (3) | wall +0.0 %, RSS -1.8 % |
| river2k | 0.117 / 0.11 / 2 (3) | 0.118 / 0.11 / 2 (3) | wall +0.9 %, CPU +0.0 % |
| save | 0.280 / 2.36 / 141 (3), save 0.023 s, load 0.031 s, 13.8 MB | 0.270 / 2.35 / 140 (3), save 0.023 s, load 0.033 s, 13.8 MB | wall -3.6 %, CPU -0.4 %, same file |
| play_turn | 1.104 / 11.06 / 66 (3) | 1.097 / 10.92 / 61 (3) | wall -0.6 %, CPU -1.3 %, RSS -7.8 % |
| play_river | 0.038 / 0.03 / 3 (3) | 0.038 / 0.03 / 3 (3) | equal |

The report's peak RSS, by allocator for the arenas (the regression found and fixed in this stream):

| report (13 flops, one after another) | wall s / CPU s / peak RSS MiB |
|---|---|
| base (per-node vectors, mimalloc) | 71.430 / 570.33 / 1153 |
| arena: arenas from the global allocator (mimalloc) | 68.790 / 553.67 / 1422 (+23 %) |
| arena2: arenas from the system malloc | 68.730 / 552.99 / 2692 (+133 %) |
| arena3: arenas mapped from the OS (committed) | 68.880 / 555.15 / 1097 (-4.9 %) |

One flop alone was already smaller with the first version (Kh7d2c 1095 -> 1006 MiB, Ks7s2s 356 -> 333 MiB): the
excess was the allocator holding each finished flop's freed arena, which the next flop's arena (another size) could
not reuse; `MIMALLOC_PURGE_DELAY=0` did not change it (1405 MiB). No `Row` or block was kept alive (checked: nothing
moves a row out of its node). Timing raw files: `raw/arena_*` (first version, all cases), `raw/arena2_report.txt`,
`raw/arena3_*`; `raw/arena3_k72r_noisy.txt` and `raw/arena3_k72r_overlapped_w32.txt` are K72r runs another stream's
`cargo test` overlapped (same CPU, longer wall), kept for the record and not used.

Notes:
- K72r's strategies, EVs and exploitability are **bit-identical** to base (`compare.py` on the fingerprints: every
  per-hand EV and root frequency equal; the fingerprint files are byte-equal), as are turn, river and the report's
  numbers: the arithmetic order did not change.
- The K72r peak drop (5.43 -> 4.73 GB) is the allocator's per-vector rounding of 1.1 M vectors (+416 MB, `pf_mem`)
  plus per-allocation headers and free-list slack; regrets and sums now take exactly 4,196 MB in one block each
  (`pf_mem flop_srp20`: arena blocks 1 + 1).
- Building the K72r tree alone (`pf_mem flop_srp20`) now peaks at 275 MB resident (5.14 GB with per-node vectors, 4.67 GB with the first arena version): the arenas'
  pages are untouched until the solve writes them.
- Build of the K72r tree 0.85 -> 0.2 s (two lazily zeroed mappings instead of 1.1 M allocations; 0.5 s with the first, allocator-backed version, which zeroed through the allocator).

### Several solves at once

`concurrent.sh`: 4 `pf_perf turn_srp` processes started together, 2 rayon threads each (11 / 4), 3 rounds.

| 4 x turn_srp at once, 2 threads each | round wall s | summed CPU s | summed peak RSS MiB | largest RSS MiB |
|---|---|---|---|---|
| base (3 rounds, median) | 1.315 | 9.95 | 111.4 | 27.9 |
| arena3 (3 rounds, median) | 1.309 | 9.74 | 101.3 | 25.4 |

Change: CPU -2.1 %, summed peak memory -9.1 % (the first arena version gave the same: 101.4 MiB).

### GPU (Metal), shared arenas vs copies

`gpu_bench` (`ONLY=gpu`, chip EV, `GPU_COPY=1` = the old copied buffers), medians of 3: turn (theta-check turn_srp,
300 iterations), flop (Kh7d2c, one 75 % bet per street, no raises, 100 iterations).

| case | copied (`GPU_COPY=1`): ms / iteration, peak RSS MiB | shared arenas: ms / iteration, peak RSS MiB | change |
|---|---|---|---|
| turn, 300 iterations | 3.66, 95.2 | 3.68, 62.8 | RSS -34 %, time +0.5 % |
| small flop, 100 iterations | 92.47, 1954 | 93.42, 984 | RSS -50 %, time +1.0 % |

GPU build (flatten) 360 -> 160 ms on the flop (medians). Results identical either way (gain 0.0540 / 0.1556 % pot, OOP EV
321.6950 / 278.8824). With the first arena version (global-allocator blocks) the shared flop peaked at 1458 MiB; the
OS-mapped arenas take it to 984 MiB. The 1 % per-iteration difference: the GPU's per-depth dispatches now read rows
in the arena's depth-first order instead of the copied breadth-first one. `raw/gpu.txt` (lines without a label prefix
are the first arena version).

### Memory estimate

`estimate::estimate` (and theta-api's `estimate_only` / memory checks) priced a node at 730 bytes (510 with 16-bit
storage) on top of the 8 (4) bytes per entry: that term carried the allocator's per-vector rounding. Re-calibrated on
the same check (`examples/bench_iso Kh7d2c full [compressed] 20`, 75 %/all-in, full tree): measured 1035 MiB f32,
595 MiB 16-bit; storage 914 / 457 MiB on 373 k nodes, so 318 / 364 bytes per node; set to 320 / 370. The K72r
benchmark tree: 4.58 GiB estimated vs 4.40 GiB measured (its nodes are smaller: 201 bytes each). The old model said
1182 / 646 MiB for the check (+14 % / +9 %).

## Correctness

- Golden UPI output (`crates/theta-upi/tests/golden.rs`, new): two scripts (a river with two sizes and raises; a turn
  with chance nodes) under all five algorithms (`auto`, `v4_small`, `v4_large`, `pio_cfr`, `original_pio`): build,
  go, calc_results, show_children, show_node, show_strategy, show_regrets, calc_ev, calc_eq, calc_eq_node,
  show_range, print_all_strats, lock_node / lock_line (go again), show_locked_combos, unlock, dump_tree (normal and
  full) / free_tree / load_tree, go after load. Recorded on 61401b9 before any change (commit cf555e3); byte-identical
  after every commit. Only the `process memory:` line of `show_tree_memory` is masked (it is the process's RSS).
- theta-check river_polar, river_srp, turn_srp: PASS, the same numbers as before to the last digit printed
  (value differences 0.001, 0.070, 0.010 % pot).
- New tests: `arena::tests` (rows disjoint and contiguous, outlive the arena, a further block when the count is short;
  a built tree is one arena per kind in depth-first order for every build option and after expansion and
  compression both ways and without sums; a loaded `.theta` keeps the arena and gives the same exploitability bits),
  `gpu::tests::shared_arenas_match_copies_bit_for_bit`.
- Old `.theta` saves load (format unchanged; `a_loaded_game_keeps_its_arena_and_bits`, `save::tests`); `.cfr`
  dump / load in the golden test.
- Test counts and the full suite: `cargo test --release --workspace --no-fail-fast`: 1079 passed, 0 failed, 12 ignored (W29's
  baseline 1068 / 0 / 12; the new tests are the golden pair, the arena tests and the GPU sharing test). With
  `--features gpu`: theta-postflop lib 161 passed, 1 ignored; theta-api `tests/gpu.rs` 5 passed.
  `scripts/check-docs.sh target-layout/release/theta`: docs cover every operation and command.
  `theta_check.txt`: theta-check's output on the final build.

## Portability

- x86_64 and aarch64, Linux, Windows, macOS: `Row` / `Arena` are plain Rust; the arena mapping is `mmap` / `munmap`
  under `cfg(unix)` (Linux, macOS, BSDs) and the system heap elsewhere (Windows `HeapAlloc`, which serves blocks of
  this size from `VirtualAlloc`). Page padding is 16 KiB, a multiple of every supported page size (4 KiB x86_64,
  16 KiB Apple silicon, 4-64 KiB aarch64 Linux).
- No SIMD was added; no machine-dependent knob (nothing for the auto-tuner).
- The GPU's no-copy wrap checks the block's alignment and falls back to copies, so it depends on nothing.

## Reproduce

    CARGO_TARGET_DIR=target-layout cargo build --release -p theta-postflop --example pf_perf --example pf_mem
    CARGO_TARGET_DIR=target-layout cargo build --release -p theta-api --example pf_perf_play
    CARGO_TARGET_DIR=target-layout cargo build --release -p theta-cli
    CARGO_TARGET_DIR=target-layout cargo build --release -p theta-postflop --features gpu --example gpu_bench
    # copy the binaries into BIN_DIR, then per case:
    results/layout_2026-12-15/quiet.sh
    results/layout_2026-12-15/bench.sh BIN_DIR LABEL k72r 3   # turn, river, river2k, report, save, play_turn, play_river
    results/layout_2026-12-15/concurrent.sh BIN_DIR LABEL 4 3
    rmdir /Users/kkhuong/Code/.bench_lock
    snake results/layout_2026-12-15/summary.py base arena3
    snake results/layout_2026-12-15/compare.py raw/base_k72r.fingerprint raw/arena3_k72r.fingerprint 1000
    BIN_DIR/pf_mem flop_srp20     # memory breakdown, arena blocks
    GPU_COPY=1 ONLY=gpu /usr/bin/time -l BIN_DIR/gpu_bench flop 100

Cases and settings are W29's (`results/pf_perf_2026-12-15/README.md`): k72r = theta-check flop_srp20 (Kh7d2c, BB
defend vs BTN open, pot 1000, stack 3500, bets 33/75 % + all-in every street, raises all-in only, cap 2, isomorphic,
f32, DCFR, to 0.3 % pot); turn / river = turn_srp / river_srp; report = `postflop_report` on the 13 "quick" flops,
100bb SRP (pot 6, stack 97), report defaults, THETA_CACHE=off THETA_TUNE=off, mimalloc; save = `.theta` save + load of
turn_srp after 100 iterations; play_turn / play_river = Play's exact street re-solve (100bb, blinds 100/200, BTN
2.5bb open, BB call, checked to the street).

## Notes for the Pio compatibility crate (stage 2, moved to the architecture refactor)

What lives where today (solver.rs is 12.7k lines: about 5.5k of Pio walk code between lines ~1700 and ~7260, and
~5.4k of tests, most of them for the walks; theta-upi's session.rs (21k lines), street0.rs and cfr.rs call into it).

Walk groups, their data and their entry points:

| group | per-decision data | entry points (Game methods / pub fns) | helpers |
|---|---|---|---|
| `v4_small` (also `auto`) | `ActionNode::v4: Option<Box<V4Small>>` (front / anchor u16 words + selector bytes, `bf` halfwords, `g`); plus `regrets` / `strat_sum` rows | `iterate_v4_small`, `v4_small_run_at`; `v4_set_strategy_hand`, `v4_set_strategy_pack`, `v4_small_held`, `v4_install_build_payload`, `v4_set_equal_tree`, `v4_lock_copy`, `v4_diff_lane_count`, `v4_river_line_quotient`, `v4_flop_turn_line_quotient`, `v4_action0_class_lanes` | `v4_walk`, `v4_strategy`, `v4_fresh`, `v4_update`, `v4_update_wide`, `v4_refresh`, `v4_recip`, `v4_bootstrap`, `q_adjust*`, `rsqrt_approx`, the pack codecs (`pack_half`, `encode_pair` / `decode_pair`, `encode_wide` / `decode_wide`, `pack_prob`, `stored_prob`), `snap_v4_small` (26 fns) |
| `v4_large` | `ActionNode::v4_large: Option<Box<V4Large>>` (`3A - 2` f32 planes per hand) | `iterate_v4_large`, `v4_large_run_at`; `v4l_set_strategy_pack`, `v4l_set_equal_tree`, `v4l_anchors_finite`, `v4l_line_quotient`, `v4l_diff_lane_count`, `v4l_action0_class_lanes` | `v4l_walk`, `v4l_strategy`, `v4l_fresh`, `v4l_update`, `v4l_update_wide`, `v4l_update_over`, the `v4l_*` lane predicates, `rcp_newton_sub`, `rsqrt_newton_sep`, `bitlog_sep`, `snap_v4_large` (20 fns) |
| `pio_cfr` | only the `regrets` / `strat_sum` rows (the walk's quantised strategies are stored there) | `iterate_pio_cfr(_mode)`, `pio_cfr_partial_at`; `pio_cfr_set_strategy_hand`, `pio_cfr_set_equal_tree`, `pio_cfr_strategy_pp`, `pio_cfr_line_quotient`, `pio_cfr_diff_lane_count`, `pio_cfr_regret_matrix` / `_share` | `pio_cfr_walk`, `pio_cfr_hand`, `pio_cfr_init`, `pio_cfr_river_mask`, `quantize_pio_cfr_small`, `pio_cfr_newton_lane`, `pio_cfr_loaded_rows` (16 fns) |
| `original_pio` | the rows (f16-rounded strategies) | `iterate_original_pio(_mode)`, `original_pio_partial_at`; `original_pio_set_strategy_hand`, `original_pio_set_equal_tree`, `original_pio_strategy_pp`, `original_pio_line_quotient`, `original_pio_diff_lane_count` | `original_pio_walk`, `_hand`, `_init`, `_probs`, the Newton / recip / f16 helpers, `_root_step`, `_flop_step`, `_leads`, `_chip_ratio`, `_scale`, `_den` (28 fns) |
| shared by the walks | `Game::suit_iso` (Pio's suit-class averaging), node flags | `mes_gap_at`, `install_mes`, `clear_chance_locks`, `strategy_pp_stop` | `Rake`, `deal`, `fold_values`, `showdown_values` (f64 terminal values), `add`, `node_steps(_mut)`, `average_suit_class(_rows)`, `river_mask_counters`, `invested_shorts`, `sse_maxss` |
| already outside solver.rs | street-0 walk (`theta-upi/src/street0.rs`), `round_up_to`, `eliminate_path` (session.rs), `.cfr` (cfr.rs), Pio's memory model (`theta-postflop/src/pio_mem.rs`), Pio's preflop tables (`pf_tables.rs`) | | |

Keep in the engine: `iterate_reference` / `cfr` / `values` / `both_values` (the f64 reference DCFR the fast kernel is
tested against), `Game::iterate` and everything fast.rs / variants.rs / gpu.rs.

Node fields that are Pio's:
- walk state: `v4`, `v4_large` (113 uses, all in solver.rs; theta's kernel never reads them);
- UPI flags: `marked`, `dead_branch` (on decisions, chance nodes and terminals; nothing in theta's solvers reads them),
  `combo_lock` (Pio's 1326 bytes; the fast kernel honours it as a per-hand mask), `locked` and `incentives` (Pio
  semantics that theta's kernel also implements: keep them as engine features or translate them into theta's
  `NodeLock` / an incentive row at the boundary).
- `Node::payload_qword_is_null` (Pio's `node+0` qword) reads `v4` / `v4_large`.

What the compat crate needs from the engine:
1. **A stable per-decision key** to keep its state beside the tree: a decision id (`ActionNode::id: u32`, depth-first
   from the builder; or the arena offset of the decision's row). A design drafted in this stream (not applied, in the
   brief's scope change): `pio::Store { slots: Vec<Mutex<Slot>> }`, `Slot { v4, v4_large }`, indexed by the id,
   fitted lazily on the first Pio walk (zero memory for theta's own solves), cleared when the root is replaced
   (`expand_isomorphic`); per-slot locks keep the parallel walks lock-free in practice. Every walk function then takes
   `&Store` (or `&mut Slot` for the leaf updates) instead of reading `a.v4`.
2. **Public access** to what the walks use now through `Game`'s privates: `Tables` (hands, weights, `same`,
   `card_hands`), `cfg`, `root` (already pub), `rake_fraction` / `rake_cap`, `iteration`, `expand_isomorphic`, and the
   f64 terminal values (`fold_values`, `showdown_values`, `deal`, `Rake`) as an engine API (`theta_postflop::terminal`?).
3. **Rows** (`regrets` / `strat_sum`) stay as they are: action-major slices per decision, Pio's shape, so the crate
   reads and writes them directly; nothing to translate.
4. Bit-exact float helpers the walks depend on: `avx_approx::rcp_unfused_scale`, `mul_add` (fused), the river strength
   order (`eval::river_strength_pos`), `iso` helpers, `pio_mem::hand_width` (move `pio_mem.rs` and `pf_tables.rs` into
   the crate too).
5. Tests: the walks' tests (most of solver.rs's 73 `#[test]`s and theta-upi's 252) move with them; the golden UPI test
   (`crates/theta-upi/tests/golden.rs`) guards the move.

For the multiway fold (theta-multiway into the postflop engine on this arena): the arena is player-count agnostic
(`Arena<T>` / `Row<T>` know nothing of players or streets). Heads-up assumptions sit elsewhere: `ActionNode::player:
usize` with `hands[player]` (fine for N players), `invested: [f64; 2]`, `Tables` arrays `[_; 2]`, the GPU flattening
(`n: [u32; 2]`, two traversers), and the fast kernel's two-reach walk. The builder's `count` must stay exact for the
one-allocation property (a short count costs only a further block, `Arena::SPILL`, and the GPU then copies).
