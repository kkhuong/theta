# GPU parity, item 1: node locks on the GPU (2026-12-21)

Kevin approved on 2026-12-20 ("lets get those things GPU compatible so we can leverage our GPU"). Scope after his
same-day decisions: native Metal on the Mac and CubeCL everywhere else; the hand-written WGSL kernel gets no new
features (it is a retirement candidate) and keeps its loud CPU fallback. Item 2 (compact, 16-bit and bunching on
CubeCL) is another agent's branch. The performance bar: the GPU runs a solve only where it measured faster than the
CPU (Kevin: "make sure it is as performant on GPU though because otherwise using CPU might be better").

Branch `theta-gpu-parity`, stacked on `theta-gpu-speed`.

**Ante structure**: none. Every spot starts postflop with the pot as dead money: 1000 chips in the bench spots
(gpu_bench / cubecl_bench: BB defend vs BTN open, stack 2000), 100 in the tests.

## What changed

- **The host plan carries locks** (`subtree_plan::lock_entry`, `Plan::lk`, kp bit `LOCK`). Each locked decision gets
  a flag per hand of the acting player: learns, frozen (plays its regret match, does not learn: theta-pio's
  `combo_lock_node`, or every hand of an `ActionNode::locked` node), or locked row (plays the row, does not learn:
  `Game::lock_strategy`'s mask). The locked rows follow, action-major. These are the CPU's rules from
  `fast::action_down` / `action_up` and `variants::walk_k`.
- **Kernels**: the Metal breadth-first kernel (`rm`, `up` / `up_rm`, `rm_li`, `up_li`; per-node `lkoff`), the Metal
  subtree kernel (`strategy`, the update loop) and CubeCL (`lock_rows`, the update loop). Each replaces the strategy
  where the hand plays a locked row and skips the regret and sum updates where the hand does not learn. The lock path
  is compiled only for a tree that has a lock (Metal `#define LOCKS`, CubeCL `Shape::locks`), so unlocked solves run
  the same kernels as before.
- **Warm start and isomorphism, as the CPU does it**: `prepare_with` and the breadth-first build call `Game::settle`.
  A lock set after a solve therefore restarts the averages (DCFR clock to 10, locked rows in the sums) before the GPU
  takes the rows. The reduced (suit-isomorphic) tree stays reduced when the lock keeps the symmetry. A
  symmetry-breaking lock has already expanded it (`lock_strategy`, main 30ecf90). Compact river locks are refused (by
  `lock_strategy` on the CPU, and in the plan if one ever reached it). Locks need f32 rows (16-bit refuses them).
- **Refused with the reason** (the solve runs on the CPU, loudly): locks on the WGSL kernel and on device `both` (the
  CPU+GPU split).
- **Correctness fix (newly loud)**: per-action incentives (theta-pio's `set_incentives_node`) are now refused by every
  GPU kernel. Before this branch no GPU kernel read them: a game with incentives on the GPU silently solved the game
  without them. None of the GPU sources mentioned incentives at theta-gpu-speed's tip `c377ad1`.
- **Router**: with device `gpu`, `postflop_lock`, ladders and `postflop_play_as_model` re-solve on the GPU. `auto`
  keeps every locked solve on the CPU, with the reason in `run.device_note`: how a locked solve's GPU/CPU ratio compares
  with its class's unlocked one is unmeasured (Timings).

## Correctness

theta-postflop `gpu_lock_tests` compares every kernel with the CPU's locked solve after the same iterations from the
same start. The bar is exploitability and EVs within 0.2 % of the pot (f32). For the last iterate the bar is
exploitability within 1.5x the CPU's plus 0.02 % of the pot, and EVs within 0.5 %. Every locked or frozen hand's
regrets and sums must be unchanged bit for bit (the locked frequencies are exact).

Run 2026-12-21 00:20 on the M3 Pro (`cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-wgpu`;
CubeCL on its Mac runtime). All pass.

| test | Metal breadth-first | Metal subtree | CubeCL (Mac) |
|---|---|---|---|
| river, per-combo + range locks (120 it.) | expl 0.00319 = CPU | 0.00319 | 0.00319 |
| river, lock after 60 iterations (warm start) | 0.03890 = CPU | 0.03890 | 0.03890 |
| turn, frozen hands + locked node + lock | 4.49973 vs CPU 4.50189 | 4.50081 | 4.49782 |
| iso turn, symmetric lock (stays reduced) | 0.16268 vs CPU 0.16164 | 0.16074 | 0.16144 (solves the full tree) |
| iso turn, one-runout lock (expands) | 0.31858 vs CPU 0.31883 | 0.32184 | 0.31776 |
| turn low_memory, lock after a parked solve | 0.04563 vs CPU 0.04480 | 0.04565 | 0.04827 |
| turn compact, lock at the turn root | 0.04526 vs CPU 0.04723 | 0.05167 | refused (no 8-bit rows; item 2) |
| a 16-bit lock is refused, as on the CPU | refused | refused | refused |
| WGSL kernel refuses locks | | | ok (gpu-wgpu) |

Exploitability in chips, pot 100. Every locked or frozen hand's rows were unchanged bit for bit on every kernel. The
whole GPU suite (`--lib gpu`, all three features: 50 tests) passes.

Rerun on the merged branch (theta-gpu-cubecl-storage merged in, ~01:30): gpu_lock_tests 10/10 pass. check-arch --strict passes (0 violations); the full suites run on the public CI.

Two CPU-side fixes found by these tests:
- `Game::lock_strategy` on a last-iterate (low_memory) game that had not been parked panicked (empty `strat_sum`).
  It now parks first, so the locked rows go where the last iterate keeps its rows.
- The GPU set-up unparks before `settle` (a parked game's restart wrote into the parked regrets).

**16-bit**: locks need f32 rows. The CPU refuses `lock_strategy` on 16-bit storage. Every GPU kernel refuses a 16-bit
tree that carries a lock (frozen hands set on it, or a lock set before the compression), in its own check ahead of the
storage check. This holds even once the subtree kernel runs 16-bit (branch theta-gpu-cubecl-storage).

## f32 sums on the GPU vs the CPU's f64

The CPU keeps showdown, fold and chance sums in f64 (guide, "The fast kernel"). All three GPU kernels (Metal
breadth-first, Metal subtree, CubeCL) keep them in f32: Metal has no f64, and the CubeCL kernel follows it.
Exploitability is computed on the CPU after the write-back, in f64. Measured with
`gpu_lock_tests::f32_sums_against_the_cpu_f64_sums` (`--ignored`).

The stress spot is the river Kh7d2c5s9h, pot 1000, stack 3000, 50 % + all-in.
- OOP: AA,KK,QQ,JJ,TT,AK,AQ,AJ,KQ,QJ,76s,43s.
- IP: AhAd, AhKd and AdKd at weight 1, everything else at weight t, above and below OOP's hands.
- OOP hands holding Ah, Ad or Kd therefore see a compatible IP mass under 1e-3 of IP's total, and nearly balanced.
- 200 iterations from scratch. Both games are then evaluated on the CPU.

Gaps are GPU minus CPU. Per-hand EVs are per compatible pair, in % of the pot.

| spot | kernel | expl CPU / GPU % pot | OOP EV gap % pot | tiny-mass hands: EV gap / strategy gap | other hands: EV gap / strategy gap |
|---|---|---|---|---|---|
| river, t = 1e-3 | Metal bf | 0.0829 / 0.0374 | 5.6e-3 | (none under 1e-3) | 1.6 / 0.054 |
| | Metal subtree | 0.0829 / 0.0829 | 3e-7 | | 7e-5 / 0.000 |
| | CubeCL | 0.0829 / 0.0829 | 2e-7 | | 5e-5 / 0.000 |
| river, t = 1e-5 | Metal bf | 0.1163 / 0.0061 | 9.4e-4 | 0.78 / 0.003 | 2.2 / 0.161 |
| | Metal subtree | 0.1163 / 0.1162 | 1.5e-6 | 1.1e-3 / 0.000 | 2e-4 / 0.000 |
| | CubeCL | 0.1163 / 0.0394 | 7.8e-3 | 0.82 / 0.001 | 0.92 / 0.114 |
| river, t = 2^-26 | Metal bf | 0.1170 / 0.1170 | 7.7e-6 | 5.0 / 0.006 | 1.1e-3 / 0.000 |
| | Metal subtree | 0.1170 / 0.0759 | 5.4e-5 | 4.9 / 0.002 | 0.21 / 0.018 |
| | CubeCL | 0.1170 / 0.1170 | 7.5e-6 | 0.087 / 0.002 | 1.2e-3 / 0.000 |
| turn Ks7d2c5h, normal ranges (100 it.) | Metal bf | 0.1183 / 0.1191 | 1.0e-3 | | 0.050 / 0.010 |
| | Metal subtree | 0.1183 / 0.1175 | 5.5e-4 | | 0.052 / 0.009 |
| | CubeCL | 0.1183 / 0.1180 | 3.7e-5 | | 0.063 / 0.009 |

Control, CPU against CPU (rerun 2026-12-21 ~01:30 on the merged branch): the same stress rivers with IP's tiny weights
moved by 1e-6 relative, f64 sums on both. Per-hand EV gaps are at most 2.4e-5 % of the pot, for tiny-mass hands and
the rest alike. **The CPU solve is stable here**, so the GPU gaps in the table are caused by the GPU's f32 arithmetic.
They are not a property of the spot.

Where the readouts come from: the GPU kernels write back only regrets and strategy sums (`gpu.rs` `copy_back`, the
subtree and CubeCL `write_back`). Every per-hand readout (`node_hand_evs`, `hand_evs`, `node_ev_weight_at`: EV / EQ /
EQR in the study layer, reports and saves) walks the tree on the CPU with f64 terminal sums. Test
`gpu_lock_tests::gpu_readouts_are_the_cpus_f64_evaluation`: after a GPU solve of the stress river (t = 1e-5 and 2^-26,
every kernel), the readout equals the reference f64 evaluation of the same strategy within 7.3e-6 relative. **A
readout never shows a GPU f32 value.** What a user sees after a GPU solve is the exact value of the strategy the GPU
found.

Reading:
- **Pot level agrees.** The OOP EV gap is at most 0.008 % of the pot on every spot. Where exploitability differs, the
  GPU's is lower: the GPU strategies are near-equilibria too.
- **The strategy differs where the compatible opponent mass is tiny.** Per pair, hands with a tiny compatible mass
  differ by up to 5 % of the pot (Metal at t = 2^-26) and up to 0.8 % (Metal breadth-first and CubeCL at t = 1e-5).
  At t = 1e-5 the difference spreads to other hands: up to 2.2 % of the pot, root strategy up to 0.16. The CPU
  control is 2e-5 %, so this is the f32 cancellation that the CPU's f64 sums remove, steering the solve to a
  different near-equilibrium.
- **Normal turn**: per-hand gaps up to 0.06 % of the pot, strategy up to 0.01. The CPU's EVs
  move about as much against themselves when its root weights change by one f32 step (EV 0.07 %, strategy 0.006): the control and its
  limits are in results/gpu_df_2026-12-21.

**Verdict.** The readouts are exact, but the GPU can return a different (equally good at pot level) strategy for hands
whose compatible opponent mass is tiny next to large blocked masses. Real ranges are far from t = 1e-5 next to
weight-1 blockers, but Kevin's bar is risk near zero, so here are the options, cheapest first:
1. **Route such spots to the CPU.** Do it when the smallest compatible-mass share of any hand at the root is under a
   threshold (1e-3, measured at set-up). This costs one pass over the ranges. The reason goes in
   `run.device_note`.
2. **Double-float (Dekker/Knuth TwoSum) accumulators** for the showdown sweep's masses and the fold per-card sums, in
   the Metal and CubeCL kernels. Estimated, not measured: about 6 flops per add instead of 1 in the terminal phase,
   roughly +10-30 % GPU time on rivers and less on turns and flops. The `gpu_bench` profile would pin it down. This
   is also the piece preflop-on-GPU (backburner) and 3-way on the GPU (docs/design/gpu_multiway_2026-12-21.md) would
   reuse.
3. Both: (1) now, (2) when 3-way needs it anyway.

**Decided (Kevin's "accuracy first, risk near zero")**: (1) now, on this branch, and (2) on a follow-up branch right
after the parity batch is green.
- Option 1 is `subtree_plan::tiny_compatible_mass`, called first in `prepare_full` (Metal subtree, CubeCL, WGSL, the
  CPU+GPU split) and in the Metal breadth-first build. It refuses when a hand with weight > 0 keeps under
  `MIN_COMPATIBLE_SHARE` = 1e-3 of the opponent's total weight compatible. Hands with every opponent hand blocked do
  not count: they never meet the range, so there is no cancellation.
- Test `the_gpu_refuses_tiny_compatible_masses`: every kernel refuses t = 1e-5 and t = 2^-26, and runs t = 1e-3 and
  the ordinary test spots.
- It is a heuristic: it reads the root's ranges only, and a tiny compatible mass can also arise deeper in the tree,
  from the strategies. Option 2 closes that.

**Release note**: GPU solves of spots where a hand's compatible opponent range is a tiny remainder of large blocked
masses could return a strategy measurably different from the CPU's. Per-hand EVs differed by up to 5 % of the pot on
a stress river; pot-level EV and exploitability were unaffected. This was the case on every GPU path already shipped
(device gpu, both, auto's GPU classes). Such spots now solve on the CPU with the reason in `run.device_note`.

## Timings (plan)

`gpu_bench` (Metal) and `cubecl_bench` (CubeCL) with `LOCKS=0`, `LOCKS=1` (OOP's root checks 30 %, IP's node after
the check always checks, the same rows for every hand: what `postflop_lock`'s frequency lock gives) and `LOCKS=combo`
(OOP's root locked for every other combo). Both sides solve the same locked game. Medians of 3 processes, under
`scripts/bench.sh lock --quiet`, ISO=1 (the reduced tree, as postflop_solve builds it).

Spots: river (river_srp), river_big (big menu), river_wide (every hand), turn, turn_twotone, flop; storages f32 and li
(low_memory). Metal: the routed kernel (breadth-first) and GPU_SUBTREE=1.

Questions:
1. The lock path's cost on the GPU: locked vs unlocked GPU ms per iteration (expected within noise: one table read per
   hand per decision on locked nodes only).
2. GPU vs CPU on locked solves per class, against the same ratio unlocked. If the ratios agree within noise, a
   locked re-solve uses its tree class's measured device (theta tune classes unchanged). If they do not, locked
   solves get a class feature of their own.

NVIDIA (Runpod, in the same session as the GPU speed agent's run): `cubecl_bench` PATH `cpu` and `cc_cuda` with
`LOCKS=0/1/combo` on river, river_big, river_wide and turn, f32 and li; plus
`cargo test --release -p theta-postflop --features gpu-cubecl-cuda --lib gpu_lock_tests` with THETA_GPU_TEST=1.

## Timings (results)

Unmeasured: no session has had a quiet machine yet. Until it has, `auto` does not send locked solves to the GPU.
