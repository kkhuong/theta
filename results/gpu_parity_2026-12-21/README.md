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
- **Router**: theta-study's `device::start` no longer sends locked spots to the CPU; `postflop_lock`, ladders and
  `postflop_play_as_model` re-solve where the solve ran. Auto's class decision for a locked re-solve: see Timings.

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

Not run yet: theta-api `tests/gpu.rs` (incl. `a_lock_after_a_gpu_solve_runs_on_the_gpu`), test-affected, golden, check-docs, check-arch.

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

Reading:
- **The pot-level results agree.** The OOP EV gap is at most 0.008 % of the pot on every spot. Where exploitability
  differs, the GPU's is lower, not higher: the stress spot is nearly indifferent, so the solve's path forks and both
  ends are near-equilibria.
- **Per-hand EVs of hands whose compatible opponent mass is tiny are not reliable on the GPU.** The worst case is up to
  5 % of the pot per pair on Metal at t = 2^-26, and 0.09 % on CubeCL. This is the cancellation f64 removes on the
  CPU. Those hands' strategies differ by at most 0.006, and their weight in any range-level number is nil.
- **The "other hands" gaps at t = 1e-5 (up to 2.2 % of the pot, strategy 0.16) are path forks of a near-indifferent
  spot, not rounding at those hands.** The same kernel at t = 1e-3 or 2^-26 agrees to 1e-3 %. These runs had no
  CPU-vs-CPU control (for example a different summation order), so the fork is inferred, not proven.
- **Normal turn**: per-hand EV gaps up to 0.06 % of the pot and strategy gaps up to 0.01. These are the ties f32
  splits (results/gpu_compact_2026-12-18), the same as before this branch.

**Verdict: not material for solve results.** Pot-level EV and exploitability are unaffected. The visible effect is
the per-hand EV (and EQR) readout of hands with almost no compatible opponent mass. If the UI ever shows those from a
GPU solve, mark or recompute them; today the study layer evaluates EVs on the CPU from the written-back strategy.
- **Proposal, not done**: double-float ("paired f32", Dekker/Knuth TwoSum) accumulators for the showdown sweep's
  win/upto masses and the fold per-card sums.
- **Cost estimate, not measured**: each add becomes about 6 flops instead of 1, in the terminal phase only. That is
  roughly +10-30 % GPU time on rivers (terminal-heavy) and less on turns and flops. The `gpu_bench` profile (reach /
  terminals / values) would pin it down.
- **Recommendation**: do it only if a GPU per-hand readout of tiny-mass hands becomes user-visible. It is also the
  reusable piece for preflop on the GPU (backburner).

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

pending
