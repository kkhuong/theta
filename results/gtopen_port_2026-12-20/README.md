# GTOpen 1.50-1.55.4 in theta (2026-12-19/20, slot b, branch theta-gtopen-dec20)

GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0) from 1.49.0 (24a4c3758, theta's `vendor/GTOpen`) to 1.55.4
(37c699d07): `git log 24a4c3758..37c699d07`, 77 commits. Kevin: "Let's add all of these things" (2026-12-19). Policy
(theta/CLAUDE.md, `NOTICE`): ideas re-implemented in theta's design and credited; **no code was copied** in this batch
(GTOpen's GPU code is CUDA over its own plan layout, its My Hands a browser reader; neither fits theta's layout).
Skipped as asked: the Leafnet refresh on the card (1.55.4; theta has no learned-value model) and the warm-start size
search (1.51.0; theta has it already).

Machine: M3 Pro (11 cores, 14-core GPU), 18 GB. Timings: `timings.sh` under `scripts/bench.sh lock --quiet` (night
window, load under 3 at the start: 2.85), release build, raw output in `raw/timings.txt`. No ante anywhere below: the
spots start postflop with the pot as given (gpu_bench: pot 1000 chips, BB defend vs BTN open, stack 2000; iso_bench:
pot 1000, stack 3500).

## 1. Paired and trips flop symmetry (GTOpen 1.50.0, PR 213 by soray42)

**theta already had it.** GTOpen kept only suit permutations that fix every board card, so 7c7dAh and trips flops got
no symmetry; theta's isomorphic build (`tree::iso_mirrors`, postflop-solver's rule) compares the board ranks of the two
suits at every deal, which is the setwise test PR 213 introduced. `tests/iso_paired.rs` (2026-12-17) pins the built
turn and river counts on 7c7dAh, 7c7d7h, 7c7dAc, two-pair and trips turns, and checks the reduced tree solves to the
full tree's numbers. Saves and locks: a lock on one runout or one that treats suits differently expands the tree first
(as on two-tone flops), so a lock keeps its meaning; saves are written from the full tree.

Measured now (`examples/iso_bench.rs`, CPU, 11 threads, 40 iterations, one 75 % bet and a 100 % raise per street, cap
2), full tree vs the reduced one:

| flop | full | reduced | memory | time per iteration | exploitability after 40 |
|---|---|---|---|---|---|
| 7c7dAh (paired rainbow) | 920 MB, 85.9 ms | 578 MB, 54.6 ms | 0.63x | 1.57x faster | 3.2964 % pot both (identical) |
| 7c7d7h (trips) | 963 MB, 86.1 ms | 306 MB, 27.8 ms | 0.32x | 3.10x faster | 2.0552 % both |
| KsKd5h (paired rainbow) | 952 MB, 88.8 ms | 598 MB, 56.4 ms | 0.63x | 1.57x faster | 1.8876 % both |
| Ks7d2c (control, no symmetry) | 973 MB, 93.7 ms | 973 MB, 91.5 ms | 1.00x | same | 2.2405 % both |

The GPU kernels solve the full tree (they expand a reduced one), so this saving is the CPU's; nothing changed here.

## 2. GPU showdown in O(m_o + m_p) (GTOpen 1.55.3, PR 265/267)

theta's **subtree** Metal kernel and the **wgpu** kernel already sweep with per-card prefix sums (O(n) per terminal).
The **breadth-first** Metal kernel (`gpu::GpuSolver`), which `device: "gpu"` runs for flop trees, ranges under 64
hands and exact bunching, did not: its default `term_tg` gave each hand two binary searches over the opponent's sorted
hands and a scan of ~1/64 of them with card checks (O(m_p (log m_o + m_o / 64))).

New kernel `term_ps` (gpu.rs, the default; `set_prefix_terminals(false)` keeps the old one): one threadgroup of 128
threads per terminal puts the opponent's reach in threadgroup memory by strength and per card segment, takes simdgroup
prefix sums of both, and each hand reads W, upto and matched from a few positions precomputed per board, the subtree
kernel's sweep layouts (`subtree_plan::layouts`, shared, not duplicated). Re-implemented on theta's layouts, not
GTOpen's code.

| breadth-first kernel, ms per iteration (median of 3, alternating) | term_tg (before) | term_ps (after) | speed-up |
|---|---|---|---|
| river_srp (200 it) | 0.2218 | 0.0967 | 2.29x |
| river_big (200 it) | 0.1957 | 0.1355 | 1.44x |
| turn_srp (200 it) | 3.8000 | 1.9773 | 1.92x |
| flop (Kh7d2c, 75 % bets, 40 it) | 96.67 | 49.75 | 1.94x |

Same answers to f32 noise: river_srp mean gain 0.0361 vs 0.0360 % pot, turn 0.1112 vs 0.1114 %, flop 1.1667 vs 1.1842 %
after 40 iterations (OOP EV 275.03 vs 274.99). Tests: `gpu::tests::gpu_matches_the_cpu_kernel` (every terminal kernel
against the CPU, turn with rake), `prefix_terminals_match_the_threadgroup_kernel` (after one iteration every regret and
strategy sum within 2e-4 of the largest entry of both `term_tg` and the CPU, on a 1081-hand river, a turn and a flop;
after 40 the solves' exploitability and EVs agree; the individual entries of all three, CPU included, drift apart
alike on the turn and flop). Set-up time is unchanged (flop 233-242 ms both). The layouts cost extra GPU memory (part of
`GpuSolver::bytes`; `layout_bytes`).

Note for routing (not changed here): with `term_ps` the breadth-first kernel is now faster than the subtree kernel on
river_srp (0.097 vs 0.156 ms) and turn_srp (1.98 vs 2.97 ms), which `gpu_kernel::GpuRun` routes to the subtree kernel
(it uses ~16x less GPU memory). `auto` on this Mac takes the GPU only for exact bunching, which runs breadth-first
already, so nothing changes by default; re-measuring the subtree / breadth-first split (`subtree_slower`) is a
follow-up for `theta tune`.

## 3. Keep the GPU set-up between flops (GTOpen 1.55.1)

GTOpen's gain is a CUDA context and its working memory kept between flops. On Metal there is no context to keep, the
regret and sum buffers are the game's own arenas (unified memory, no copy) and nothing is read back. What remained was
the shader compile, so a compile cache (a resource-manager registry of compiled libraries and pipelines) was built and
measured: **no measurable gain**, because Metal already caches compiled shaders itself (in the process and on disk).
Six set-ups in a row (`GPU_BUILDS=6`): turn 52-56 ms the first, 7 ms after with or without the cache (subtree 5.5 ms);
flop 242-248 ms the first, 205-214 ms after (levels) and 696-699 vs 683-688 ms (subtree) without / with it. The flop's
set-up is the CPU's table building (the flattened tree, the plans), which depends on the flop and cannot be reused.
Following "GPU changes ship only when measurably better", the cache was dropped; `gpu_bench GPU_BUILDS=N` stays for
the question.

## 4. Full precision on the GPU for reports (GTOpen 1.55.2)

Already so: `postflop_solve`'s `storage` auto picks f32 first whenever it fits the memory limit (spots/storage.rs), and
no report, size comparison, flop batch or My Hands path passes a storage (checked: theta-study and theta-api callers,
the app). The flop batch's "both" worker refuses anything but f32. Where the GPU's full tree (1.5x) does not fit, the
flop solves on the CPU, still in f32. GTOpen's drift came from compact rows on the card, which theta does not choose
while f32 fits.

## 5. Native-CPU builds from source (GTOpen 1.51.0)

Done by the setup agent in slot a (branch theta-setup, 1343d71 "setup builds the processor-tuned copy by default
(same-bits check, --portable skips it)"): scripts/setup.sh builds the portable copy, then `scripts/build-native.sh`,
and uses the tuned binaries only when `scripts/same-bits.sh` gives identical answers. Nothing to add here.

## 6. My Hands ODDS (GTOpen 1.53.0 / 1.54.0)

`my_hands` computes `decisions[].odds` in Rust from the hand's own amounts and the solve's values (formulas:
docs/reference/my_hands_odds.md): facing a bet, pot odds, the combo's equity against the betting range, the call's EQR
(got / equity), call minus fold, MDF beside the solve's continue share; for the hero's bet or raise and the solve's
bluffs with his cards, the folds a bluff needs beside how often the solve folds to it against his two cards
(`spots::exploit::odds_reads`, reach and strategy only). The sums close exactly: (got - pot odds) x (pot + call) =
EV(call) - EV(fold). The page draws one row per number (name, value, bar with the mark it is read against, the sum in
the hand's amounts), definitions in tooltips, light theme. Tests: `myhands::tests::the_money_at_a_decision`
(bet, raise, a shove bigger than the stack, nothing faced) and `reviews_preflop_and_postflop_decisions`
(theta-api: every call's sums close, net x (pot + call) = gain, eqr x equity = got, needs = risk / (risk + pot)).

## 7. My Hands WHY against every alternative (GTOpen 1.52.0)

Before: theta's WHY compared a bet or raise with a check or call only. Now `Game::why` explains any louder action
against a quieter one (fold, check or call, bets by size); a call has no reply, so it gets one stand-in reply and its
gain over the fold splits into value / draw / pays / bloat, read as Ahead / Catches up / Loses / Loses later, with a
kind of call (`exploit::call_kind`: bluff-catcher, value call, drawing call, float, call to improve). `postflop_why`
takes any base and target and says `closes`. `my_hands` adds `decisions[].whys`: the hero's action against every
solved choice (the fold, or one the range takes at least 5 %), best first, each with `edge_bb` = EV(yours) - EV(other);
the page shows one block each (the older `why` block for results without `whys`). Tests: `why::tests::
any_two_actions_add_up` (river and turn: bet vs bet, call vs fold with only the call parts, raise vs fold and vs call;
parts add to the EV difference of the two children hand by hand), `exploit::tests::call_kinds`, and the theta-api test
above (each comparison's parts add to its gain, the edge is the mix's EV difference).

**Golden cases** `my_hands` and `my_hands_icm` were re-recorded: they gain `whys` and `odds` (842 added lines, no line
removed or changed: every existing value is as before).

## GPU suit symmetry (Kevin 2026-12-20: "yes let gpu have these savings too")

Until now every GPU kernel expanded a suit-isomorphic tree to the full tree first (and `postflop_solve` built the full
tree for a GPU run), so the savings of item 1 were the CPU's only. Now the three kernels solve the reduced tree as it
is, reading a left-out card's subtree through its twin with the hands' suits swapped, as the CPU's `chance_sum` does:

- breadth-first Metal (`gpu.rs`): each chance node's mirrors (`moff`, `mir`) and the hand permutations (`perm`) in the
  `up` / `up_li` kernels;
- subtree Metal (`gpu_subtree.rs`) and wgpu (`gpu_wgpu.wgsl`) through the shared plan (`subtree_plan::Plan::mir`, a
  chance node's `lc` names its list): after the representative child's walk, its value row goes through one
  threadgroup row and every hand adds its twin's entry;
- `postflop_solve` keeps the reduced build for a GPU run (its memory estimate the reduced tree's), except with exact
  bunching (the terminal kernel reads per-board weights) and on device both (the CPU+GPU split's top walk on the CPU
  sums chance nodes itself), which build the full tree as before.

**Symmetry, the one subtle part.** A reduced tree is exact only while the strategies stay symmetric under the swap:
the CPU's f64 sums give twin hands the same f32 values, the GPU's f32 sums in other orders did not, and on the last
iterate the drift fed itself (KsKd5h, low_memory: the root's twin regrets 50 % apart by iteration 600, exploitability
0.068 vs the CPU's 0.013 % pot; `gpu::tests::li_reduced_symmetry`, ignored). Every kernel now gives each hand its orbit
representative's value at a traverser's decision (`subtree_plan::orbit_table`; the breadth-first kernel's `symm`
pass, the subtree and wgpu kernels through the same threadgroup row). After that the twins' regrets are equal to the
bit (asymmetry 0) and the last iterate ends with the CPU (0.0110 vs 0.0130 % pot at 600).

**Tests** (every kernel, f32 with sums and low_memory; 7c7dAh, 7c7d7h, KsKd5h and two-tone turns Kh9h5d2d, Ah9h5d2d;
the subtree kernel at 1 unit, 5 and the best cut): `gpu::tests::reduced_trees_match_the_cpu_and_the_full_tree`,
`gpu_subtree::tests::reduced_trees_match_the_cpu_and_the_full_tree`, `gpu_wgpu::tests::wgpu_reduced_trees_match_the_cpu`
(wgpu on its Metal backend here; CI's lavapipe on the mirror). With sums: exploitability and both EVs within 0.2 % of
the pot of the CPU's reduced and full solves and of the GPU's full solve (measured within 0.01 % pot). The last
iterate: the best of the checkpoints 400-800 within 1.5x the CPU's (`crate::li_best`: a last iterate forks at f32
ties and oscillates; the CPU itself jumped from 0.0056 to 0.0204 % pot between 1200 and 1600 on KsKd5h). The wgpu
shader with the reduced path is validated by naga (`wgpu_shader_validates`). The rest of the GPU suite (42 tests) and
theta-api's GPU and device tests pass unchanged.

**Measured** (`timings_iso.sh` under `scripts/bench.sh lock --quiet`, load 2.99 at the start, release build,
`gpu_bench` spots: BB defend vs BTN open, pot 1000 chips, no ante; flops one 75 % bet per street, stack 3500; the turn
33 / 75 % + all-in, cap 2, stack 2000; f32 with sums unless noted; medians of 3, alternating; raw
`raw/timings_iso.txt`). Full tree = the path before (what `postflop_solve` built for a GPU run); reduced = now.

| spot, kernel | full: ms / iteration, GPU bytes | reduced: ms / iteration, GPU bytes | speed-up |
|---|---|---|---|
| 7c7dAh flop, breadth-first | 48.98, 817 MB | 36.13, 515 MB | 1.36x |
| 7c7d7h flop, breadth-first | 50.77, 847 MB | 19.03, 271 MB | 2.67x |
| 7c7dAh flop, subtree | 122.6, 69 MB | 68.2, 32 MB | 1.80x |
| 7c7d7h flop, subtree | 123.1, 71 MB | 31.1, 13 MB | 3.96x |
| Kh9h5d2d turn, breadth-first | 2.020, 30.3 MB | 1.703, 22.1 MB | 1.19x |
| Kh9h5d2d turn, subtree | 2.816, 1.82 MB | 2.706, 1.56 MB | 1.04x |
| 7c7dAh flop, breadth-first, low_memory | 44.5, 819 MB | 33.5, 516 MB | 1.33x |
| Kh9h5d2d turn, breadth-first, low_memory | 2.25, 30.3 MB | 1.63, 22.2 MB | 1.38x |

No class got slower, so no routing to the old path was needed. Mean gain after the same iterations agrees to the
solve's accuracy (7c7dAh 1.3588 vs 1.3634 % pot, OOP EV 435.157 vs 435.169). GPU bytes are `GpuSolver::bytes` /
`SubtreeSolver::bytes` (beyond the game's own rows, which shrink in the same proportion: item 1's table). wgpu on
NVIDIA: the kernel is the same plan and WGSL as the Metal subtree kernel's; a Runpod measurement can follow the merge.

## Follow-up: locks after a reduced last-iterate solve (branch theta-gpu-iso-expand)

A node lock that breaks the suit symmetry (one runout) after a low_memory or compact solve expands the reduced tree
while the game is parked; `Game::expand_isomorphic` lost the parked regrets (low_memory solved on from zero regrets:
7c7dAh exploitability 0.537 vs the full tree's 0.676 after lock + 40 iterations, which the exact CPU reduction must
match) and built sums rows for a low_memory game. Fixed (unpark, build without sums, park again); tests
`solver::expanding_a_last_iterate_game_keeps_its_answer`, theta-api `lock_after_reduced_solve`.

**Behaviour change:** postflop_lock at a decision kept in the compact storage's 8-bit rows (the river) is now refused
with a message ("the compact storage cannot lock a decision kept in 8-bit rows (the river); solve with low_memory or
f32 storage to lock it"); before it panicked.
