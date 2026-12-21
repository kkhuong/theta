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

| test | Metal breadth-first | Metal subtree | CubeCL (Mac, cc runtime) |
|---|---|---|---|
| river, per-combo + range locks | pending | pending | pending |
| river, lock after 60 iterations (warm start) | pending | pending | pending |
| turn, frozen hands + locked node + lock | pending | pending | pending |
| iso turn, symmetric lock (stays reduced) / one-runout lock (expands) | pending | pending | pending |
| turn low_memory, lock after a parked solve | pending | pending | pending |
| turn compact, lock at the turn root | pending | pending | refused (no 8-bit rows; item 2) |
| WGSL kernel refuses locks | | | (gpu-wgpu) pending |

theta-api `tests/gpu.rs::a_lock_after_a_gpu_solve_runs_on_the_gpu`: pending.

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
