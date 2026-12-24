# Dead-card rivers on the GPU, and the case for a default (2026-12-23, branch theta-dead-rivers-gpu)

**On by default since** (2026-12-23, `results/dead_rivers_default_2026-12-23`). When this page was written
`THETA_DEAD_RIVERS` was off and nothing here changed that; the page is the case for turning it on.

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
- `dead_river_trees_with_a_nodelock_match_the_unmerged_tree`: the turn's first decision nodelocked (the merge stays,
  section 3). The CPU's merged and unmerged solves agree, each kernel's merged solve agrees with its unmerged one, and
  the locked rows are untouched on the GPU.

The gaps (pot 4,400 chips; "EV gap" is the larger of the two players' EV differences, chips; frequencies: the largest
root-frequency difference, points; raw lines in raw/gpu_vs_cpu.txt). The CPU's merged and unmerged solves give the
same exploitability to every printed digit, so the GPU's gap to one is its gap to the other:

| tree | iterations | CPU | Metal breadth-first | Metal subtree | CubeCL (Metal) |
|---|---|---|---|---|---|
| turn Ks7d2c4h, f32 with sums | 60 | 3.37255 | 3.32239, EV gap 0.030, freq 0.08 | 3.35868, EV gap 0.011, freq 0.02 | as Metal subtree |
| turn, last iterate | 300 | 5.91623 | 9.46331 (bar 9.75), EV gap 0.128, freq 1.40 | 5.31567, EV gap 0.011, freq 0.37 | as Metal subtree |
| flop Ks7d2c, f32 with sums | 60 | 8.93758 | 8.99249, EV gap 0.002, freq 0.02 | 8.97137, EV gap 0.001, freq 0.006 | as Metal subtree |
| flop, last iterate | 300 | 3.24910 | 3.66561, EV gap 0.110, freq 0.05 | 3.37806, EV gap 0.058, freq 0.05 | 2.90042, EV gap 0.005, freq 0.06 |

All inside the existing bars (f32: 8.8 chips = 0.2 % of the pot; last iterate: 1.5x the CPU's + 0.88 chips, EVs
within 22 chips). The breadth-first kernel's last-iterate gap is the largest, as it is on trees without dead rivers.

The nodelocked test (`dead_river_trees_with_a_nodelock_match_the_unmerged_tree`) compares each kernel's merged solve
with the same kernel's unmerged solve, not with the CPU. Metal subtree and CubeCL: merged and unmerged give the
same bits (exploitability 129.83654 both). Metal breadth-first: 1.86981 vs 1.96024, EVs within 0.0005 chips.

**A pre-existing gap found on the way (not dead rivers, not fixed here).** On that locked spot (OOP's whole turn
range locked to a mixed row at `r:0`), after 400 iterations the CPU, Metal subtree and CubeCL all report
exploitability 128.7 chips (2.9 % of the pot), but Metal breadth-first reports 0.07, with or without the merge. The
EVs agree to 0.01 chips. Cause, from the per-node averages (raw/locked_breadth_first_gap.txt): facing the locked
2,904 bet, IP's current strategy folds every hand, so on the CPU IP's reach after a call is exactly 0. The CPU walk
then skips that river subtree (`fast.rs`: a chance node with no opponent reach is worth 0). OOP's river decisions
after bet-call never train and stay at the uniform 50/50 average, and IP's best response calls and exploits them.
Metal subtree and CubeCL do the same, bit for bit. Breadth-first leaves IP a tiny call frequency in f32 and trains
those rivers. Neither result is wrong as CFR. The CPU's number is the true exploitability of its average strategy,
but the strategy off the path is untrained. That matters for nodelocked study: a locked line that the opponent
never continues leaves the strategy behind it at uniform. A follow-up for the owner: train off-path nodes (as GTOW
does for unreached lines), or report them as unreached.

The earlier version of this test (each kernel against the CPU) failed on breadth-first for this reason alone.

Also re-run (unchanged code paths through the new stride): the reduced-tree (suit isomorphism) GPU tests
`gpu::tests::reduced_trees_match_the_cpu_and_the_full_tree`, the same in `gpu_subtree`, `checked_reduced_runs_give_the_same_bits`,
`gpu::tests::*`, `subtree_plan::*`: all pass.

Test runs (raw logs not kept in the repo). All went through the gate (`gate.sh`) with
`CARGO_TARGET_DIR=~/Code/.theta-target-theta-dead-rivers-gpu`, and `THETA_GPU_TEST=1` for the GPU ones:
- `cargo nextest run --profile fast-test --cargo-profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -E 'test(/dead_river|bad_mirror_tables|checked_reduced_runs|reduced_trees_match|breadth_first_bounds|plan_with_an_index|every_plan_the_solver|subtree_plan::|gpu::tests::/)'`:
  26 run, 26 passed (1,003 s)
- the same features, `--lib -- dead_river`: 3 run, 3 passed (the every-kernel test, the nodelocked one in its final
  form, the first-iterations one)
- `-p theta-postflop --lib` filtered on `dead_river|symmetry|model_lock|save::|bunching|lock|expand|iso`, GPU on:
  43 run, 42 passed. The one failure was the first form of the nodelocked GPU test, on breadth-first (above); it was
  rewritten and passes.
- integration: theta-postflop `tests/dead_rivers.rs` (6 tests, including the 4 new composition tests), `symmetry`,
  `iso_paired`, theta-pio `tests/dead_rivers_cfr.rs`: all pass
- `cargo check -p theta-study --tests`, the `speed_exp` example: build clean
- `scripts/pre-ci.sh --ref theta-dead-rivers-gpu --no-ops`: ok (fmt warn-only, as on main; the new files are
  rustfmt-clean)

## 3. It composes with the rest

| with | result | test |
|---|---|---|
| suit isomorphism | both kinds of mirror in one tree (Ks7s2s4d: clubs and hearts swap, dead rivers of other suits merge); spade rivers (a flush suit) stay built; the full build's answer | `dead_rivers_compose_with_suit_isomorphism` |
| nodelocks above the rivers | **the merge now stays** (it expanded the whole tree before): every merged river is reached from the same turn decision, which the lock changes alike for all of them | `dead_rivers_with_a_nodelock` (`r:0`), GPU: `dead_river_trees_with_a_nodelock_match_the_unmerged_tree` |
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

`speed_exp dead SPOTS ID --device cpu|metal|cubecl` (this branch; `--device` is new), off then on, solving to 0.05 % of
the pot, checking every 10 iterations. Raw JSON lines in raw/dead_*_{cpu,metal,cubecl}.jsonl (Metal = the subtree kernel; CubeCL on its native Metal
runtime). Spots: a narrow 4-bet pot
(QQ+, AK, A5s vs QQ+, AK, Ks7d2c, 15bb behind into 44bb) and a tight 3-bet pot (TT+, AQ+, KQs vs 99+, AJ+, KQ,
Ah9d4c), both from results/speed_exp_2026-12-22/narrow_spots.json (illustrations, not library spots), and the
library spot 3bp_a94r (BB 3-bet vs BTN, 40bb, results/flop_target_2026-12-20/spots.json). Exploitability in % of the
pot, EVs in chips (100 = 1bb). No antes in these postflop spots.

| spot | device | dead rivers | iterations | exploitability (% pot) | EV OOP | EV IP | nodes | entries | river cards built | dead mirrors | seconds (noisy) | s/iter (noisy) |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 4bp_k72r_narrow | cpu | off | 90 | 0.048756 | 1966.9226 | 2433.0774 | 88564 | 1671676 | 30576 | 0 | 2.82 | 0.0314 |
| 4bp_k72r_narrow | cpu | on | 90 | 0.048756 | 1966.9226 | 2433.0774 | 54672 | 1034140 | 18668 | 11908 | 0.79 | 0.0088 |
| 4bp_k72r_narrow | metal | off | 90 | 0.049091 | 1966.9180 | 2433.0819 | 88564 | 1671676 | 30576 | 0 | 5.21 | 0.0579 |
| 4bp_k72r_narrow | metal | on | 90 | 0.048505 | 1966.9230 | 2433.0770 | 54672 | 1034140 | 18668 | 11908 | 3.76 | 0.0418 |
| 4bp_k72r_narrow | cubecl | off | 90 | 0.049091 | 1966.9180 | 2433.0819 | 88564 | 1671676 | 30576 | 0 | 3.22 | 0.0358 |
| 4bp_k72r_narrow | cubecl | on | 90 | 0.048505 | 1966.9230 | 2433.0770 | 54672 | 1034140 | 18668 | 11908 | 3.12 | 0.0347 |
| 3bp_a94r_tight | cpu | off | 230 | 0.046388 | 978.2467 | 1011.7533 | 231448 | 11802824 | 58800 | 0 | 8.80 | 0.0383 |
| 3bp_a94r_tight | cpu | on | 230 | 0.046388 | 978.2467 | 1011.7533 | 160347 | 8187668 | 40475 | 18325 | 5.97 | 0.0260 |
| 3bp_a94r_tight | metal | off | 240 | 0.049103 | 978.2442 | 1011.7558 | 231448 | 11802824 | 58800 | 0 | 18.13 | 0.0755 |
| 3bp_a94r_tight | metal | on | 260 | 0.047375 | 978.2343 | 1011.7656 | 160347 | 8187668 | 40475 | 18325 | 15.61 | 0.0600 |
| 3bp_a94r_tight | cubecl | off | 230 | 0.049638 | 978.2470 | 1011.7529 | 231448 | 11802824 | 58800 | 0 | 10.67 | 0.0464 |
| 3bp_a94r_tight | cubecl | on | 270 | 0.046661 | 978.2306 | 1011.7694 | 160347 | 8187668 | 40475 | 18325 | 10.27 | 0.0380 |
| 3bp_a94r | cpu | off | 150 | 0.048024 | 1219.9287 | 770.0713 | 231448 | 65906280 | 58800 | 0 | 31.52 | 0.2101 |
| 3bp_a94r | cpu | on | 150 | 0.048024 | 1219.9287 | 770.0713 | 231448 | 65906280 | 58800 | 0 | 36.48 | 0.2432 |
| 3bp_a94r | metal | off | 150 | 0.048094 | 1219.9291 | 770.0709 | 231448 | 65906280 | 58800 | 0 | 26.45 | 0.1764 |
| 3bp_a94r | metal | on | 150 | 0.048094 | 1219.9291 | 770.0709 | 231448 | 65906280 | 58800 | 0 | 26.67 | 0.1778 |
| 3bp_a94r | cubecl | off | 150 | 0.048043 | 1219.9291 | 770.0709 | 231448 | 65906280 | 58800 | 0 | 32.75 | 0.2184 |
| 3bp_a94r | cubecl | on | 150 | 0.048043 | 1219.9291 | 770.0709 | 231448 | 65906280 | 58800 | 0 | 31.52 | 0.2102 |

**Seconds are noisy:** other agents' builds ran throughout (load average 20 to 34 on 11 cores). Judge by the exact
columns.

- **CPU: lossless, exactly.** Same iterations, same exploitability, same EVs to every digit on all three spots.
  The tree is 38 % smaller on the 4-bet pot (entries 1.67M to 1.03M) and 31 % smaller on the tight 3-bet pot
  (11.8M to 8.2M). The CPU took 0.28x and 0.68x the time (noisy).
- **Metal subtree: same answer within f32.** The GPU sums in a different order, so the merged tree is not bit-identical
  to the unmerged one. EVs differ by at most 0.0005 % of the pot, exploitability at the stop by at most 0.002 % of
  the pot. On the tight 3-bet pot the merged solve crossed 0.05 % at 260 iterations instead of 240 (two checks
  later, f32 noise at the stopping line: 0.047 vs 0.049 % at the stop). Time 0.72x and 0.86x (noisy).
- **CubeCL: the same.** The 4-bet pot gives the same numbers as Metal subtree. On the tight 3-bet pot the merged
  solve stopped at 270 iterations instead of 230. Time 0.97x and 0.96x (noisy; CubeCL's per-iteration cost here is
  dominated by launches, not tree size).
- **Why the GPU's merged and unmerged runs stop at different iterations:** f32 drift, not the merge. A probe on a
  copy of the tight 3-bet pot (raw/tight_drift_by_iteration.txt) gives the same numbers merged and unmerged after 1
  iteration on every kernel, and numbers within 1e-8 of the pot after 2. After that the f32 runs drift apart
  chaotically. By 100 iterations the CPU (f64 sums) is at 4.53 chips, merged and unmerged alike. The GPU runs land
  between 4.09 and 5.96, and in that probe the merged runs landed closer to the CPU than the unmerged ones (Metal
  subtree 4.21 vs 5.42). In speed_exp, on the tight 3-bet pot, both GPU kernels' merged runs happened to land on the
  slow side. The new test `dead_river_trees_match_the_unmerged_tree_in_the_first_iterations` pins the early
  agreement (1e-6 of the pot) on every kernel. The GPU's drift from the CPU on unmerged trees (5.96 vs 4.53 at 100
  iterations on breadth-first) predates this branch.
- **The library spot does not merge.** 3bp_a94r's wide ranges hold a card of every rank, so no river is dead: zero
  dead mirrors, the same tree, the same answers on and off (CPU and Metal bit for bit). The time differences (1.16x
  CPU, 1.01x Metal) are noise on an identical tree. The merge pays only where both ranges leave whole ranks out:
  4-bet pots, tight 3-bet pots, late-street spots after narrowing lines.

## 5. The case for the default

**Recommendation: make it the default.** The owner decides; this branch does not flip it.

For:
- **Lossless on the CPU, shown bit for bit:** the same iterations, exploitability and EVs on every spot measured
  here and in speed_exp_2026-12-22, plus the `dead_rivers_are_lossless` tests.
- **The GPU now takes it.** All three kernels solve merged trees within the existing GPU-vs-CPU bars, and agree with
  their unmerged solves to 1e-6 of the pot before f32 drift sets in. The bounds layer checks the new identity row,
  and the broken-table tests cover it.
- **It composes:** suit isomorphism, nodelocks (now cheaper: a lock above the rivers keeps the merge, where before
  every lock on a dead-river tree expanded the whole tree), player models, the subtree plan, 16-bit storage, Pio
  `.cfr` (byte-identical) and theta's native saves (now recorded in the file).
- **Costs nothing where it does not apply:** wide ranges build the same tree (the library spot above).
- **Pays on narrow ranges:** 31 to 38 % fewer entries, so less memory and fewer flops per iteration (narrow 4-bet
  and 3-bet pots, deep-tree turn and river spots).

Against, and what to do first:
1. **The bunching effect** was wrong with the merge on (fixed on this branch: `set_bunching` unmerges). Any other
   feature that makes the 8c and 8d rivers differ must also unmerge. Today that is bunching and river nodelocks,
   both handled. A new feature of that kind needs the same check (a note on `IDENTITY_PAIR` says so).
2. **Saves:** a native save from a merged game opens only into a merged game (now refused with a clear reason, and
   theta-study builds the game as saved). Once the default flips, older narrow-range saves made with it off still
   open, because the file records the setting.
3. **The memory estimate** (`estimate`) does not know about the merge, so it overstates narrow spots by up to the
   38 %. That is safe (it errs high), but the hardware picker may choose a slower path than needed. Teach the
   estimate before or with the flip.
4. **Goldens:** solve outputs do not change (lossless), but any golden that prints node or entry counts for a
   narrow spot will change. Re-record those with the flip.

The flip itself is one line: in `Game::build`, `dead.unwrap_or_else(|| env THETA_DEAD_RIVERS == "1")` would default
to on, with `THETA_DEAD_RIVERS=0` to turn it off.
