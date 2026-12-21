# Refactor phase 3, Pio part: theta-pio (2026-12-16)

Phase 3 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md), its Pio part: `theta-pio` = theta-upi plus the
Pio code that was inside the postflop engine, taken out group by group through the arena's boundary (Pio's
action-major layout is the engine's row layout, so nothing is copied). theta-hrc and theta-history are separate
steps of phase 3. Branch `theta-p3-pio` on main 909b398 (phase 2 merged). Machine: M3 Pro (5 P + 6 E cores), 18 GB,
shared with two other agents (load 15-60, swap up to 4 GB during the day). Correctness with the `fast-test`
profile; timings with `--release`.

## What moved where

| From | To | Notes |
|---|---|---|
| crate `theta-upi` (`theta_upi`) | crate `theta-pio` (`theta_pio`) | the program keeps its name `theta-upi` (`[[bin]]`), `theta upi` and the API operation `upi` unchanged; theta-api imports `theta_pio` (6 files, import lines only) |
| theta-postflop `solver.rs`: the Pio walks (`v4_small`, `v4_large`, `pio_cfr`, `original_pio`), their partial solves (`*_run_at`, `*_partial_at`), the MES gap, the per-node helpers (set_strategy packs, equal strats, line quotients, diff lanes, strategy_pp, lock copies, river masks, suit-class average, `clear_chance_locks`) and their 77 tests | theta-pio `walk/` (`mod.rs`, `v4_small.rs`, `v4_large.rs`, `pio_cfr.rs`, `original_pio.rs`; tests in `walk/tests/`, one file per walk) | the walks were `Game` methods; they are `PioGame` methods. Code moved as it was (scripted extraction by item); the per-node helpers take the decision's Pio slot instead of reading `a.pio`. solver.rs 12,765 -> 2,291 lines |
| theta-postflop `avx_approx.rs` (+ `avx_rcp.bin`), `pio_mem.rs`, `pf_tables.rs`, `river_order.rs`, examples `gen_pf_tables`, `bench_pio` | theta-pio, same names | Pio-only |
| `ActionNode::pio` (`PioNode`: combo-lock bytes, incentives, `v4`, `v4_large`), `marked` / `dead_branch` on every node kind, `Game::suit_iso`, `Node::payload_qword_is_null` | theta-pio `game::PioGame` (`PioNode` per `ActionNode::id`, flags per node path, `suit_iso`), `walk::payload_qword_is_null` | below |
| what theta's kernels read of Pio's state: the combo lock (as 1326 bytes in Pio's order, translated each iteration by `fast::combo_lock_mask`) and the incentives | engine state with engine names: `ActionNode::frozen()` (hands in the game's order) and `incentives()`, with the strategy lock in one box `ActionNode::extra` (`NodeExtra`) | theta-pio translates the bytes once when a UPI command sets them (`walk::set_combo_lock`) |
| 16-bit storage body `Box<Packed>` (a heap block per compressed decision) | the node arena, right after the decision's body (`NodeBox<Packed>`) | the extra item from phase 2's report; logged separately below |

**The state beside the tree.** `PioGame` is theta's `Game` (it derefs to it) plus: one slot per decision, indexed
by `ActionNode::id` (the depth-first decision number the arena work introduced for this), each behind its own lock so
the walks (every decision visited once per walk, on several threads) take the slot of the decision they visit; Pio's
node flags (`MARKED`, `DEAD_BRANCH`) by the node's child-index path (they exist on terminals and chance nodes, which
have no id); `suit_iso`. The engine gained `Game::tree_stamp()` (new for every build and every `expand_isomorphic`):
the state belongs to one stamp, so a rebuilt tree reads as having none, which is what the old code did (expansion
built new nodes without the old ones' `pio`, marks or combo locks). `Session` holds a `PioGame`; `with_game` still
hands theta-api a `&mut Game`.

**Node sizes.** `ActionNode` loses `pio` (8 B) and the two flags and gains nothing: the strategy lock moved into
the same rare-settings box as the frozen hands and incentives (`extra`, 8 B, was `lock`), and `packed` grows from a
`Box` (8 B) to a `NodeBox` (16 B): 168 bytes before and after (160 at the intermediate commit). `ChanceNode` 88 and
`Node` 40 unchanged. So the memory estimates (`postflop_estimate`, theta-api goldens) and `treebuild`'s
fingerprint are unchanged.

## Gates

| Gate | Result |
|---|---|
| Full suite | `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast` (`--test-threads 4`): **1,110 run, 1,109 passed, 1 failed** (golden_api `gui_misc_args`, the outside clock failure below), 14 skipped, 124 binaries ([nextest.log](nextest.log)); doctests: 12 binaries, 0 run, 1 ignored ([doctests.log](doctests.log)) |
| UPI golden (theta-pio `golden`) | byte-identical under every algorithm (in the suite; also in every intermediate run) |
| `.cfr` round trips (`golden_formats`) | identical |
| Other goldens | golden_cli, golden_formats, golden_ranges identical; golden_api identical except `gui_misc_args`, an outside failure: its tracker-import SQL has `date(handtimestamp) <= tomorrow`, recorded as 2026-12-17, now 2026-12-18 once UTC passed midnight (fixed on slot C's branch, "golden case gui_misc_args pins tracker_import's clock"). No golden re-recorded |
| theta-check | river_polar, river_srp, turn_srp **PASS**, value diff 0.001 / 0.070 / 0.010 % pot, as in phases 1 and 2 ([theta_check.log](theta_check.log)) |
| Node types | `scripts/check-arch.sh` now checks that theta-postflop's `ActionNode` / `ChanceNode` / `Node` hold no Pio field: 0 (main: 9). Pio in theta-postflop: 26 lines in 5 files, all comments (main: 592 lines in 11 files) |
| check-docs | `scripts/check-docs.sh`: docs cover every operation and command |
| slot verify | `scripts/slot.sh verify a`: the test binaries name only this slot's checkout |
| check-arch | 20 -> 18, no new violation (below) |

## Benchmarks: A/B against main 909b398

Both builds `--release`, the same way (`cargo build --release -p theta-postflop -p theta-api -p theta-preflop
-p theta-cli -p theta-pio` with the suite's examples), run alternately old, new, old, new under one hold of the
shared benchmark lock (16:41-17:23, [ab.sh](ab.sh), [ab.log](ab.log)), other agents' test runs still going (load
14-26). Only the cases that run through the changed code (postflop and Pio; the branch does not touch preflop,
FGS, nash, MTT or Monte Carlo, so those were skipped to keep the lock short): `scripts/bench.sh run ... --reps 2
--only k72r,turn,river,river2k,report,play_turn,play_river,save,conc_turn4,treebuild` per round
([ab/](ab/pooled.md), pooled with [pool.sn](pool.sn): medians of the 4 processes of each build). Ante: none (the pot
is dead money at the root), as every postflop case.

| case | main 909b398 | phase 3 Pio | time | footprint | RSS | answers |
|---|---|---|---|---|---|---|
| k72r | 167.7 s | 119.4 s | -28.8 % (old_1 ran in the heaviest load) | 4438.1 -> 4438.2 MB, +0.0 % | +0.2 % | same |
| turn | 0.320 | 0.295 | -7.8 % | -0.6 % | -0.6 % | same |
| river | 0.000 | 0.000 | 0 | 1.7 MB, +2.4 % (40 KB) | +1.9 % | same |
| river2k | 0.120 | 0.120 | 0 | 1.6 -> 1.7 MB, +2.9 % (50 KB) | +2.2 % | same |
| report | 67.66 | 64.01 | -5.4 % | 1038.8 -> 1049.6 MB, +1.0 % | +0.2 % | same |
| play_turn | 1.130 | 1.210 | +7.1 % (runs 1.09-1.48 vs 1.11-1.40) | +0.9 % | +0.8 % | same |
| play_river | 0.040 | 0.040 | 0 | -4.0 % | -3.5 % | same |
| save | 0.290 | 0.285 | -1.7 % | 136.3 -> 139.3 MB, +2.2 % (runs 131.7-137.3 vs 134.1-143.0) | +2.1 % | same |
| conc_turn4 | 1.397 | 1.297 | -7.1 % | +0.1 % | +0.1 % | same |
| treebuild | 0.145 | 0.140 | -3.4 % | 0.0 % | 0.0 % | same (node sizes 168 / 88 / 40 B) |

**16-bit (compressed) heads-up solves** ([compressed_ab.sh](compressed_ab.sh), `PF_PERF_COMPRESS=1`: isomorphic
16-bit build, solve, then `set_compression(false)` to read; alternately):

| spot | n | main wall / CPU s | phase 3 wall / CPU s | footprint MiB | RSS MiB | answers |
|---|---|---|---|---|---|---|
| turn_srp | 3+3 | 0.36 / 3.40 | 0.36 / 3.35 | 46.6 -> 47.0 (+0.9 %) | 48.0 -> 48.4 | same |
| flop_srp20 (K72r) | 1+1 | 184.1 / 1720.1 | 191.9 / 1713.1 | 6567.8 -> 6582.1 (+0.2 %) | 3937 -> 4297 (swap) | same |

**The Pio walks through the program** (`theta-upi < tools/upi-harness/scripts/flop_srp.upi`: K72r, `auto` =
v4_small, 20 steps; alternately, 2 each; replies identical with timings masked): wall 84.5 -> 86.6 s (runs 86.3 /
82.6 vs 91.9 / 81.4), CPU 727 -> 723 s, footprint 6061 -> 6109 MiB (+0.8 %), RSS 6048 -> 6081 MiB.

Reading: no time regression (every time difference is inside the runs' own spread under load; CPU of the long
cases equal or lower). Private memory equal within the suite's 2 % except the tiny river processes (+40-50 KB) and
`save` (+2.2 %, overlapping runs); the 16-bit flop +0.2 % (one run each). Where memory moved and why:

- The Pio walks keep their per-decision state in a table beside the tree: one locked slot (`Mutex<Option<Box<..>>>`,
  24 B) per decision, made when Pio state is first stored (`PioGame::parts`): about 14 MB on this 1.76M-node tree, a
  part of the +48 MB (+0.8 %) of the v4_small run above (both builds' two runs were within 5 MB of each other; the
  rest is not explained yet). Before, the pointer was inside every `ActionNode` (also theta's own trees); that
  word now holds the 16-bit body's handle.
- The 16-bit bodies now sit in the node arena: a compressed solve has one heap block fewer per decision, but after
  `set_compression(false)` the 56-byte bodies stay in their chunk until the tree is dropped (they were freed one by
  one before): the +0.2 % / +0.9 % peak of the compressed runs, which read through `set_compression(false)` at the
  end. A solve that stays compressed holds the same bytes as before minus the allocator's per-block rounding.
- After the A/B one more change went in (`3b8a716`): clearing a strategy lock a decision does not have allocates
  nothing (a `.theta` load set "no lock" on every decision through a box allocated and freed each time; the `save`
  case), not timed again to keep the lock short.

Against the phase-0 baseline ([compare_vs_phase0.txt](compare_vs_phase0.txt), new_1 only): **no answer
(fingerprint) changed**; the flags are time under load and the tiny processes' RSS (evaluator table pages, as in
phases 1 and 2), the preflop cases missing because they were not run.

## The 16-bit storage body in the node arena (phase 2's open item)

`ActionNode::packed` was `Option<Box<Packed>>` (a 56-byte heap block per compressed decision: the two 16-bit rows'
handles and their scales). It is `Option<NodeBox<Packed>>`: in a compressed build the body is allocated in the node
arena right after the decision's own body, and `Builder::count` (compressed) includes it, so the tree's metadata is
still one chunk of exactly the counted size (test `estimate::tests::compressed_count_matches_the_built_tree`);
`set_compression(true)` on a built tree puts the bodies in a node arena of their own. `NodeBox` is 16 bytes (pointer +
owner), 8 more than the `Box`, paid for by the removed `pio` pointer: `ActionNode` stays 168 bytes, so neither the
memory estimates nor `treebuild`'s fingerprint changed. Timings: the compressed rows above; answers bit-identical.

## Architecture checklist

`scripts/check-arch.sh`: **20 -> 18** violations ([arch_violations.txt](arch_violations.txt); before:
[arch_before.txt](arch_before.txt), the phase 2 branch head).

| group | main | phase 3 Pio | gone |
|---|---|---|---|
| deps | 6 | 5 | "target crate theta-pio does not exist yet" |
| dup | 0 | 0 | |
| api-solver | 4 | 4 | (phase 4) |
| unsafe | 7 | 7 | theta-upi's `session.rs` 8 is theta-pio's `session.rs` 8 (moved, not new) |
| size | 3 | 2 | theta-postflop `solver.rs` (12,765 -> 2,291 lines); the moved walk tests are split per walk (`walk/tests/`, the largest 1,694) |

New checks in the script (both pass): theta-postflop's node types hold no Pio field (`pio`, `marked`,
`dead_branch`, `v4`, `v4_large`, `combo_lock`; main: 9), and the Pio info line counts mentions outside comments (0).
The crate map has theta-pio (was theta-upi).

## Lines

| crate | main | phase 3 Pio | |
|---|---|---|---|
| theta-postflop (`src/**/*.rs`) | 29,705 | 18,157 | solver.rs 12,765 -> 2,291 |
| theta-upi -> theta-pio (`src/**/*.rs`, tests in `src` included) | 26,168 | 38,042 | + the walks (4,700), their tests (5,125), avx_approx, pio_mem, pf_tables, river_order, `game` |

## Golden re-records

None.

## Behaviour kept

- Expanding an isomorphic tree drops Pio state, as before (the old expansion built new nodes without `pio`, marks,
  combo locks or incentives; the stamp now says so explicitly). theta's own strategy lock is carried over, as before.
- A combo lock is stored twice in different forms (Pio's 1326 bytes in theta-pio for the UPI readers and the v4
  walks, the engine's frozen-hand flags for theta's kernels); the only writers are `set_combo_lock` /
  `clear_combo_lock`, which set both. The kernels used to translate the bytes every iteration; the result is the
  same bits (UPI golden, `frozen_hands_do_not_learn`).
- `show_node`'s flag word, `list_nodes_with_flag_on` and the `.cfr` chance records read the flags from the side
  table; same output (golden).

## Decisions for the owner

1. The Pio walks hold a per-decision lock (an uncontended `Mutex` per slot) so the side table can be shared by the
   parallel walks; the alternative is splitting the table by subtree at every parallel split (no lock, more code in
   four walks). Measured cost: Pio walk wall time within noise (84.5 vs 86.6 s, CPU lower). Fine as is?
2. `theta-cards`' `iso/board.rs` still holds Pio-specific helpers (`scatter_lock_bytes`, `dealt_card`,
   `image_card`, `scatter_range`), placed there in phase 1; they could move to theta-pio too (not done: foundations
   out of this part's scope).
3. Memory notes still say to port hiros changes "into theta-upi": the crate is theta-pio now (program name unchanged).
