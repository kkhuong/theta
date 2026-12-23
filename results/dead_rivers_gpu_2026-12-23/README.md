# Dead-card rivers on the GPU, and the case for a default (2026-12-23, branch theta-dead-rivers-gpu)

**Nothing here changes a default.** `THETA_DEAD_RIVERS` stays off; this page is the case for turning it on, for the
owner to decide.

Background: results/speed_exp_2026-12-22 (experiment 1). At a river deal, two cards of one rank in suits that cannot
make a flush, held by no hand of either range, lead to river subtrees CFR computes identically. Theta builds one and
reads the other through it with the identity permutation (`tree::IDENTITY_PAIR`, a mirror with "suit pair" 6). Same
EVs, exploitability and iteration counts; a narrow 4-bet pot 38 % smaller and 0.55x the time. It could not become a
default because the Metal and CubeCL kernels refused such trees.

## 1. The GPU kernels take it

The hand-permutation tables the kernels read for a left-out card had the six suit swaps per player. They now have a
7th row, the identity (`subtree_plan::PERM_ROWS = 7`, `subtree_plan::hand_perms`, shared by all three kernels):

| kernel | change |
|---|---|
| Metal subtree (`gpu_subtree.rs`) | the shader's stride is `PERM_ROWS` (a `#define` from the Rust constant) |
| Metal breadth-first (`gpu.rs`) | its two shaders' stride 7 (a compile-time assert ties it to `PERM_ROWS`); its table is `hand_perms`' (was a copy) |
| CubeCL (`gpu_cubecl.rs`) | `PERM_ROWS` in the walk |
| all | the "the GPU does not solve a tree with dead-card rivers" refusals are gone |

Bounds (the checks that let the kernels launch unchecked):
- `subtree_plan::bounds::mirrors` (Metal subtree and CubeCL): a mirror's pair must be < 7 (was < 6), the table must
  hold 2 x 7 rows.
- `gpu::bounds::check` (Metal breadth-first): pair < 7, and it now checks the permutation table at all (length 2 x 7
  rows, every entry a hand < maxh); before, it trusted the table.
- Broken-table tests: Metal subtree (`reduced_plans_with_bad_mirror_tables_are_refused_before_launch`) and CubeCL
  (`a_plan_with_an_index_out_of_range_is_refused`) gained a dead-river plan and three cases: a table of the six swaps
  only (the old layout), an identity-row entry past the hands, a pair of 7. The old "pair 6 is refused" case now
  uses 7 (6 is valid). `gpu::bounds` gained `breadth_first_bounds_check_mirror_pairs_and_perm` (pair 6 passes, 7 and a
  six-row table and an entry past the hands are refused). CubeCL's `every_plan_the_solver_builds_passes` covers
  dead-river turns and flops (f32 and last iterate) at three cuts and three thread shapes.

## 2. GPU = CPU on dead-river trees

`gpu_dead_rivers_tests.rs`, run on this Mac with `THETA_GPU_TEST=1` on all three kernels (Metal breadth-first, Metal
subtree, CubeCL on its native Metal runtime; `--features gpu,gpu-cubecl,gpu-cubecl-metal`):

- `dead_river_trees_match_the_cpu_on_every_kernel`: a narrow 4-bet pot (QQ+, AK, A5s vs QQ+, AK) on Ks7d2c4h (turn)
  and Ks7d2c (flop, river bets only), f32 with sums (60 iterations, `Bar::F32`: exploitability and EVs within 0.2 %
  of the pot, root frequencies within 1 point) and the last iterate (300 iterations, `Bar::LastIterate`). Each kernel
  against the CPU's solve of the same merged tree (`gpu_check::gpu_vs_cpu`) AND against the CPU's unmerged build; the
  tree is still merged after the GPU solve (solved as it is, not expanded).
- `dead_river_trees_with_a_nodelock_match_the_cpu`: the same with the turn's first decision nodelocked (the merge
  stays, section 3), the locked rows untouched on the GPU.

GAPS_TABLE

Also re-run (unchanged code paths through the new stride): the reduced-tree (suit isomorphism) GPU tests
`gpu::tests::reduced_trees_match_the_cpu_and_the_full_tree`, the same in `gpu_subtree`, `checked_reduced_runs_give_the_same_bits`,
`gpu::tests::*`, `subtree_plan::*`: all pass (TEST_RUNS).

## 3. It composes with the rest

| with | result | test |
|---|---|---|
| suit isomorphism | both kinds of mirror in one tree (Ks7s2s4d: clubs and hearts swap, dead rivers of other suits merge); spade rivers (a flush suit) stay built; the full build's answer | `dead_rivers_compose_with_suit_isomorphism` |
| nodelocks above the rivers | **the merge now stays** (it expanded the whole tree before): every merged river is reached from the same turn decision, which the lock changes alike for all of them | `dead_rivers_with_a_nodelock` (`r:0`), GPU: `dead_river_trees_with_a_nodelock_match_the_cpu` |
| nodelocks on a river | the rivers are built one by one first (`Game::unmerge_dead_rivers`, keeps suit isomorphism; it expanded everything before) | `dead_rivers_with_a_nodelock` (`r:0:c:c:8c`), `dead_rivers_are_lossless` |
| player models (`lock_player_*`) | unmerged first (was: full tree), then the suit-isomorphism rules as before | (existing model tests) |
| **the bunching effect** | **bug found and fixed**: bunching weights each terminal by the folded players' chance of holding none of its cards, so 8c and 8d rivers are NOT alike under it (against a board with a club and a diamond the folded ranges' card removal differs). The merge stayed: EV 0.5 and 1.0 chips off in a 4,400-chip pot (0.02 % of the pot), exploitability 2.14 vs 2.05 chips. `set_bunching` now unmerges first (suit isomorphism kept). Off by default, so no solve was hit unless `THETA_DEAD_RIVERS=1` was set with bunching. | `dead_rivers_with_the_bunching_effect` (failed before the fix) |
| the subtree plan | the plan carries identity entries; bounds as section 1; every cut (1 unit, a few, the best) | CubeCL `every_plan_the_solver_builds_passes`, the GPU tests |
| theta's native save (`.theta`) | **gap found and closed**: the file lists the built tree's decisions, so a save of a merged tree did not open into an unmerged game (and the reverse) with a misleading "another game, or a flop solve saved before 2026-12-21" error, and flipping the default would have made existing narrow-range saves unopenable. Now the meta records `"dead_rivers": true` (only when on: other saves stay byte for byte), `install` refuses a mismatch with the reason, and theta-study's `load_native` builds the game as it was saved (`Session::set_dead_rivers`, `Game::with_dead_rivers`), whatever `THETA_DEAD_RIVERS` says then | `dead_rivers_native_save_round_trip` |
| Pio's `.cfr` | `dump_tree` expands first; the merged and unmerged solves write **byte-identical** files, which load back with the same results | theta-pio `dead_rivers_cfr` |
| 16-bit storage | as before (speed_exp): the same answer as its full build | `dead_rivers_are_lossless` |

Not merged (by design, unchanged): runout rules, the compact storage; the GPU's 16-bit rows and bunching expand the
tree before planning, as they do for suit isomorphism.

## 4. Measured

MEASURE_SECTION

## 5. The case for the default

CASE_SECTION
