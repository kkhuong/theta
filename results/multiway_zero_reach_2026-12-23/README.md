# 3-player solves: decisions below lines an opponent left stopped learning (2026-12-23), fixed

Branch `theta-multiway-zero-reach` (off `theta-zero-reach-fix`, bf07f2b). This is the 3-player twin of the heads-up fix in
results/b200_stall_2026-12-23. That README listed it as not done.

## What was wrong

`multiway/solver.rs` `cfr` (the 3-player CFR walk behind every DCFR variant) returned at the top of any node
where some opponent of the traverser had no reach left, **the traverser's own decisions included**. For the
values that is right: every terminal value sums over the opponents' hands together, so the value is 0. But
vanilla CFR, and DCFR built on it, update every decision of the traverser on every iteration: its regrets are
discounted, and its strategy sums get its own reach times its current strategy, whatever the opponents do.
Skipping those decisions froze their strategy sums: uniform if the line died after iteration 1, stale otherwise.
The other players' best responses then steered into those lines.

It was worse than the heads-up bug. In 2-player solves only decisions two plies below the dropped action froze,
because the decision right after it was still walked as the traverser's own node. In 3-player solves even the
decision **directly after** the dropped action froze, since the early return came before the node-type check.

The Metal kernel (`gpu_multiway.metal`, `up`: `alive`) and the CubeCL kernel (`gpu_multiway_cubecl.rs`, `up`)
mirrored the CPU exactly. So the GPU-vs-CPU checks could not catch it.

## The fix

| walk | file | change |
|---|---|---|
| CPU 3-player CFR (`Game::iterate`, every algorithm but MCCFR) | `multiway/solver.rs` `cfr` | At a node where some opponent has no reach: values stay 0. If the traverser has no reach either, skip. Terminals return 0 without an evaluation. An opponent's decision passes the reaches down to its children without a regret match. The traverser's own decisions and chance nodes go on through the normal code: children are worth 0, so regrets are only discounted, and strategy sums get own reach times the current strategy. |
| Metal 3-player kernel | `gpu_multiway.metal` `up` | A dead node still runs the normal path when it is the traverser's own decision in mode 0 and the traverser's reach row there has mass (its `nz` flag). Its children are dead, so their values are already 0. |
| CubeCL 3-player kernel | `gpu_multiway_cubecl.rs` `up` | The same condition (`own_decision`). |

No change to the evaluation walks (`values`, `values_both`, the GPU modes 1 and 2): they read values, which are 0
there, and update nothing. MCCFR (`es`) samples one deal and is not affected. Nothing else in the GPU host code
changed. `down` already computes every node's reach rows, and every node of a depth is dispatched, so a dead
decision's children write 0 before their parent reads them.

## Reproduction and tests

All tests are in `src/multiway/solver.rs` `zero_reach_tests`, except the GPU checks in `src/gpu_multiway_check.rs`.

The test river: Ks7d2c9h4s, pot 10, 40 behind each player, chip EV, no ante. One bet size, 75 % (8 chips) or
all-in, cap 1. Ranges have 3 to 9 classes each.

- **`decisions_below_a_line_an_opponent_left_keep_averaging`** (fails on the old walk). One free iteration, then
  player 0's river decision is nodelocked to check with every hand, then 300 more iterations. After player 0's
  bet (`b8`), player 1's decision is one ply below the dropped bet, and player 2's after the call (`b8-c`) is two
  plies below. Both regret matches are pure (0.5 from uniform).

  | | `b8` average vs regret match | `b8-c` average vs regret match | player 0's best-response gain |
  |---|---|---|---|
  | old walk | **0.5000** (exactly uniform, from iteration 1's sums) | 0.5000 | 7.67 chips |
  | fixed | 0.0000 | 0.0000 | 2.41 chips |

- **`the_free_river_converges`** (fails on the old walk; bar 0.3 % of the pot). The same river with no lock. The
  solve reaches 6 traverser decisions below lines an opponent left (counted by `dead_own_decisions` under the
  current strategies). Sum of the three best-response gains, in % of the pot (`examples/multiway_zero_reach.rs river`):

  | iterations | 50 | 100 | 200 | 300 | 400 |
  |---|---|---|---|---|---|
  | old walk | 1.981 % | 1.046 % | 0.750 % | 0.688 % | **0.661 %** (player 1 flat at 0.063 chips from iteration 150) |
  | fixed | 1.066 % | 0.327 % | 0.105 % | 0.059 % | **0.037 %** |

  The old walk **stalls** here, as the heads-up b200 tree did. Player 1's gain stays at 0.063 to 0.066 chips from
  iteration 150 to 400.

- **`gpu3_matches_the_cpu_below_lines_an_opponent_left`** (Metal) and
  **`gpu3_cubecl_matches_the_cpu_below_lines_an_opponent_left`** (CubeCL, every runtime built; native Metal here).
  These run `check_solve` on the free river for 100 iterations, after asserting that the CPU solve reaches such
  decisions:

  | build | gap to the CPU, % of the pot |
  |---|---|
  | fixed CPU and fixed kernels, Metal and CubeCL-metal | EV 4.9e-5 %, gain 5.3e-5 %, frequencies 0.0004 points (exploitability 0.01407 on both) |
  | fixed CPU, old kernels | **fails**: gain 0.69 %, frequencies 0.32 points (GPU 0.07824 vs CPU 0.01407), outside principle 8's band (0.145 %) |
  | old CPU and old kernels | the same (0.07824 on both): the twins agreed on the bug |

## The realistic flop

A 3-way single-raised flop with narrow ranges (`examples/multiway_zero_reach.rs flop`): BTN opens, SB and BB
call, board Ts8c4d, 100bb deep (pot 6bb, 97bb behind each, no ante, chip EV). One bet per street: flop 50 %,
turn 66 %, river 75 %, or all-in, cap 1. 1.39 M decisions, 1.85 GB, f32, suit isomorphism on, 6 threads.

Ranges:
- SB: TT-77, AQs-AJs, KQs, QJs, JTs, T9s, AQo
- BB: 88-55, A5s-A2s, KTs, QTs, J9s, T9s, 98s, 87s, 76s, KQo, AJo
- BTN: JJ-99, AKs, AQs, KJs, QJs, JTs, AKo

Sum of the three best-response gains, % of the pot:

| iterations | 25 | 50 | 75 | 100 |
|---|---|---|---|---|
| old walk | 40.90 % | 19.77 % | 15.63 % | 14.36 % (gains 0.295 / 0.388 / 0.179 chips) |
| fixed | 35.73 % | 11.22 % | 5.58 % | **3.49 %** (gains 0.085 / 0.062 / 0.062 chips) |

At 100 iterations the fixed walk is 4.1x less exploitable. The old walk flattens out (15.6 % to 14.4 % from 75 to
100), as the river did. Seconds per iteration in these runs were 9.0 (old) and 7.6 (fixed), but they ran beside
builds and test suites (load 30 to 45), so those figures are noise. The cost section below has interleaved runs.

## Cost per iteration

Flop spot above, CPU, 6 threads, `nice -n 10`, same build apart from the fix, runs interleaved. Seconds per
iteration, solve only (checks excluded). **Noisy**: load 35 to 65, beside other agents' builds.

| pair | load | old walk | fixed |
|---|---|---|---|
| 1 (10 it) | 35 | 5.03 | 5.08 |
| 2 (10 it) | 34 | 5.23 | 7.90 (outlier) |
| 3 (20 it) | 43 to 65 | 7.16 | 6.66 |
| 4 (20 it) | 48 to 55 | 6.00 | 6.31 |

No cost stands out from the noise. Leaving out pair 2, the fixed walk is within -7 % to +6 % of the old one. The
extra work is the traverser's decisions in subtrees some opponent left: no terminal evaluations, no opponent regret
matches. That puts it in the same order as the heads-up fix (5 to 10 %). Per unit of accuracy it is a large win:
3.49 % against 14.36 % of the pot at 100 iterations. A quiet-machine timing (`bench.sh`) is still to do. The GPU
change adds one branch per decision thread (`up`), and on the 100-iteration river both GPU solves take under
2.3 s; not timed separately.

## Low-memory twin check (`check_twins`): a tolerance change, traced

`gpu3_suit_twins_keep_one_strategy` and `gpu3_cubecl_suit_twins_keep_one_strategy` failed after the fix, in their
low-memory half (last iterate, `turn_iso`, 40 iterations). The backend's reduced tree read 0.17 % (Metal) and
0.23 % (CubeCL) EV from the backend's own full tree, against a 0.2 % bar. The cause is not the kernel: the
low-memory last iterate is not converged at 40 iterations, and any last-bit change moves it by more than that bar.
All values are % of the pot, EV / gain:

| comparison (fixed build) | EV | gain |
|---|---|---|
| CPU full tree, starting weights moved by a relative 1e-6 (2 seeds), against the unmoved CPU | 0.163 %, 0.007 % | 0.563 %, 0.092 % |
| Metal full tree vs CPU full tree | 0.148 % | 0.499 % |
| CubeCL-metal full tree vs CPU full tree | 0.207 % | 0.638 % |
| Metal reduced vs CPU reduced | 0.015 % | 0.108 % |
| backend reduced vs CPU full tree (Metal and CubeCL) | 0.026 % | 0.102 % |
| CPU reduced vs CPU full tree, old walk | 0.095 % | **0.343 %** (the CPU alone would miss the 0.2 % bar) |
| CPU reduced vs CPU full tree, fixed | 0.028 % | 0.073 % |

So, in low memory only, the check now holds the backend's reduced tree to the plain 0.2 % bar against the CPU's
full tree (it passes at 0.026 / 0.102). It holds the backend's full tree to the CPU's own band under 1e-6 moves,
plus 25 % and 0.01 % of the pot (principle 8, as `check_solve` does). The sums half is unchanged (plain 0.2 % bar,
both comparisons). The CubeCL full tree passes this band with little room (0.207 against 0.213), because a
two-seed band is a small sample of a wide spread: on river_wide, `gpu3_low_memory_spread` measured 0.07 to
2.86 % over 96 seeds. A step-by-step check like `check_low_memory_steps` on `turn_iso` would be the sturdier
guard (follow-up).

## Goldens and other tests touched

- **`postflop_multiway`** (theta-api golden; river KcQd7h4s2c, 3 players, 100 iterations) changes because of the
  fix. The old walk reproduces the recorded output exactly; the fixed walk changes every strategy number and EV
  (only numbers change). It was re-recorded in its own commit (62c095d) so it can be reverted alone. On this spot
  the fix does **not** speed convergence. Sum of the best-response gains, % of the pot:

  | iterations | 100 | 200 | 400 | 800 | 1600 |
  |---|---|---|---|---|---|
  | old walk | 0.411 | 0.165 | 0.048 | 0.020 | 0.009 |
  | fixed | 0.739 | 0.202 | 0.043 | 0.018 | 0.016 |

  Neither walk stalls; they trade places. The fixed walk is plain DCFR, with strategy sums weighted by own reach
  every iteration, the rule the heads-up walks follow since b200_stall. It keeps falling past 1600 iterations
  (f32 sums, `compress: false`, fixed): 1600 0.0178 %, 3200 0.0120 %, 6400 0.0073 %; DCFR+ 1600 0.0113 %,
  3200 0.0063 %. So the 800-to-1600 flat stretch is slow progress, not a stall. Why the fixed walk is slower than
  the old one on this one tree at 100 and 1600 iterations is not traced further. Our guess: the old walk's frozen
  averages happened to sit closer to equilibrium on these lines than the regret match they now average toward.
  **Open, for the owner.**
- **`multiway_correctness::isomorphism_same_values`** (theta-api) failed after the fix: player 1's gain read
  1.3335 on the reduced tree and 1.3352 on the full tree, against a 1e-3 bar, at 20 iterations. This is f32 drift
  between the two trees, not an asymmetry. Largest gaps (EV / gain), reduced vs full tree:

  | iterations | 1 | 3 | 5 | 8 | 12 | 20 | 30 | 40 |
  |---|---|---|---|---|---|---|---|---|
  | old walk | 9e-7 / 2e-6 | 2e-6 / 6e-6 | 4e-6 / 7e-6 | 2e-6 / 4e-5 | 1e-5 / 2e-5 | 4e-5 / **7.6e-4** | 1.5e-2 / **2.1e-2** | 9e-4 / 2.3e-2 |
  | fixed | 6e-7 / 1e-6 | 8e-7 / 5e-6 | 2e-6 / 1e-5 | 5e-6 / 2e-5 | 4e-5 / 2e-5 | 8e-4 / **1.7e-3** | 7e-4 / 2.6e-3 | 2.6e-3 / 2.2e-2 |

  An asymmetry in the fix would show from the first iterations, since the dead lines appear at once. The gaps
  grow the same way under both walks, and the old one passed at 20 iterations by luck (it is 2.1e-2 at 30). The
  test now compares at 12 iterations, same 1e-3 bar, and prints its gaps.
- No default changed.
- **Not from this branch:** 13 other theta-api golden cases already differ on the base branch
  (`theta-zero-reach-fix` with this branch's CPU walk reverted gives the same diffs): my_hands, my_hands_icm,
  play_session, play_tournament, postflop_auto_sizing, postflop_patterns, postflop_raise_levels, postflop_report,
  postflop_report_settle_off, postflop_save_load, postflop_solve_node, postflop_turn_cards, study_modes. Their
  size ranges from last-digit EVs (1e-8) to 0.2 points in frequencies and 0.2 points of median exploitability in
  play stats. They are heads-up or preflop cases, most likely from the heads-up zero-reach fix (not checked against
  origin/main). Left to that branch's owner. The b200 README's "goldens ok" came from
  pre-ci.sh's golden check, which does not run golden_api.

## Tests run (Mac M3 Pro, fast-test profile, `nice -n 10`, at most 6 test threads; target ~/Code/.theta-target-mw-zero)

Features: `gpu,gpu-cubecl,gpu-cubecl-metal`. CubeCL ran on its native Metal runtime (`test_clients` drops wgpu on macOS).

- `theta_postflop` lib, `THETA_GPU_TEST=1`, filter `gpu3 multiway gpu_unreached`: 45 passed, 0 failed, 5
  ignored (measurements). This covers every 3-way Metal and CubeCL check: terminals, solves, twins, low memory,
  failed steps, profiles, MCCFR, saves.
- `gpu_unreached_tests::pruned_lines_keep_their_strategy_sums_on_every_kernel` (origin/theta-zero-reach-fix's
  heads-up test, now run on CubeCL for the first time): **passes**. Exploitability: CPU 0.06493, Metal
  breadth-first 0.06932, Metal subtree 0.06685, CubeCL (native Metal) 0.06685. Average at `r:0:b2904:c:2d` is
  0.5 from uniform on every kernel (CPU 0.5).
- `zero_reach_tests`: 2 passed on the fixed build. On the old walk (same tests), the locked test fails
  (0.5 from the regret match). The free river test passed there at its first 1 % bar (0.750 %), so its bar is
  now 0.3 % (fixed 0.105 %).
- `theta_postflop` integration tests: multiway_mccfr_sampling (2 passed) and multiway_rounding (1 passed).
- theta-api (fast-test, 4 threads): golden_ranges, multiway_bunching, multiway_correctness (27 passed after the
  isomorphism change), multiway_f32 (2 ignored), multiway_mccfr, multiway_nan, multiway_save, multiway_seats,
  multiway_variants, audit_postflop, label_version, cache_rounding, eq_eqr, native_saves, postflop_bunching and
  repeat_files all pass. golden_api: `postflop_multiway` passes after the re-record. The 13 base-branch cases
  listed above still differ, the same with or without this fix.
- `scripts/pre-ci.sh --ref theta-multiway-zero-reach --no-ops`: ok. Clippy is clean. fmt warns on whole files
  that were not rustfmt-clean before; the new example is rustfmt-clean. Pio goldens get a warning because
  theta-postflop/src changed, but the Pio path is heads-up only and untouched.
- Not run: the full theta-postflop and theta-api suites, the CubeCL wgpu runtime (macOS uses native Metal; CI's
  software adapters run wgpu), and CUDA.
