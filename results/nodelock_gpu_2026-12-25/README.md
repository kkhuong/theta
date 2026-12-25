# Nodelocks on the GPU: preflop Monte Carlo, 3-way postflop (2026-12-25)

Branch `theta-nodelock-gpu`, on 949fe178b. Asked for by the owner: nodelocks on the GPU "pre and postflop and 2-way, 3-way, and 4+ way".
"3-way" is exactly 3 players, "3+ way" 3 or more.

## 1. What this touches (written before the code)

### Where it stood

| solve | nodelocks on the CPU | on the GPU before |
|---|---|---|
| 2-way postflop | per hand (locked rows), frozen hands, whole decisions | yes, both kernels, f32 and compact turns; 16-bit refuses them on the CPU too |
| 3-way postflop | per hand: `Game::lock(line, player, strategy, mask)`; no frequency targets, no frozen hands | refused by `gpu_multiway_plan::unsupported` |
| 4-way postflop | the same `Game::lock` | no GPU solver |
| preflop Monte Carlo | per action and hand class (`Decision::lock`), a whole-range frequency per action (`set_targets`) | refused by `McSolver::gpu_refusal`, and before the first deal by the API |
| preflop enumerated | per action and hand class | the GPU does the three-way sums only |

### How the CPU holds a lock, and what follows

**3-way postflop.** The locked row replaces the hand's strategy, current and average, after regret matching and after the suit twins are tied
(`ActionNode::apply_lock`). Regrets and strategy sums go on being updated (unlike 2-way, where a locked hand does not learn): an unlocked hand
goes on "from where the regrets are". The best response of the locked player itself ignores its lock (`Mode::Best` takes the best action
everywhere), so its gain is what the lock costs it (as it was; section 4 changes it on every device). On the GPU: one more pass over the strategy rows, after `rm` / `avg` and `tie`. Nothing
else in the kernels reads a strategy from anywhere but those rows.

**Preflop Monte Carlo.** `Decision::current` gives a locked decision's strategy per hand class: fixed where the locks leave one free action or
none, else the free actions share the rest by their regrets. A decision with a frequency target plays one action per class, the best by mean
value plus the action's edge; every update of it moves the edges. A batch of deals is played against a frozen snapshot, so for the batch both
are a strategy the host can work out with the CPU's own function. The kernel needs only to know that such a row is a strategy, not regrets.

**What a locked decision's log entries are for.** They are not needed to hold the lock. They are kept, because the CPU keeps these numbers too:
the action values shown for the decision, its count of updates, and what the hand plays after an unlock.

### What could go silently wrong, and what notices

| danger | place | what guards it |
|---|---|---|
| the device ignores a lock or holds half of it | both kernels of each engine | Monte Carlo: every update of a locked decision in the log must carry the snapshot's row, bit for bit, before anything is applied (`check_out`). 3-way: the locked rows are read back from the device and compared, bit for bit, before a state is written back or a gain is believed |
| "never a fold beside a free check" applied to a locked fold | `FLAG_FOLD_DESPITE_CHECK` | not set where the row is a strategy; test with a locked fold beside a check |
| a locked class explored at random (the others then learn against a hand that never plays so) | `pexp` is per decision, the CPU decides per class | the exploration probability travels per class in a locked decision's rows; test on the estimator |
| all actions locked with a sum under 1 | the CPU plays the rest as action 0 | the host puts the rest there; test |
| a frequency target controlled with a batch's delay (it could swing) | `Store::update_target` once per entry, the strategy a batch old | the entry's own strategy is worked out again when it is applied, as the CPU does; test: the frequency reached |
| a lock made mid-run (`lock_after`, a session's step, a chunk) and the old tables still on the device | the plan is kept while its tables are the same | the plan is worked out before every sampling and the rows before every batch; test: lock, unlock, lock again |
| `auto` taking a locked solve to the GPU on an unlocked measurement | class keys | the class gets the extra `locked`; not measured is the CPU, and the note says so |
| the answer says "gpu" and the CPU ran, or the reverse | `run_block`, `device_note` | existing tests turned round: the device's deals are counted |
| suit twins (3-way): a lock on one twin only | reduced trees copy one twin to the other | the lock comes after the tie, as on the CPU. The API writes the tree out in full when a call has locks. Test: both twins locked, one twin locked, against the CPU |
| dead-card rivers | 2-way only; 3-way trees have none | - |
| ICM, bounties, FGS | 3-way `pairs` reads reaches; preflop payoffs are in the end tables | tests with ICM and with a bounty |
| marginal bunching | weights at the terminals, after the reaches | test: a lock with bunching |
| 16-bit games (3-way) | decoded to f32 on the device, encoded on write-back; the lock is f32 on both | test |
| predictive variants | refused on the GPU as before | the refusal's test |
| timed unlocks (`until_iteration`) | the loop on the GPU does not lift a lock | refused with the reason before; now lifted before the same iteration as on the CPU (section 4); test: the bits of a solver built again at each lift |
| write-back and saves | regrets and sums go back; the lock stays in the game | test: write back, go on on the CPU, against the CPU alone |
| Windows (Vulkan; DirectX 12 is gone since the same day) | here a lock is a small kernel of its own (3-way) or no new branch in a loop (Monte Carlo: an offset) | the lavapipe job on Windows, below |
| an index past a buffer | new lists, new rows | `bounds` of each engine, a broken plan per new index |
| memory | rows of the locked decisions, one more float per class and locked decision (Monte Carlo) | counted in `Plan3::bytes`; the Monte Carlo snapshot is sized by the plan |
| an unlocked solve changes | same kernels | its plan, passes and seeds' results must be the same bits |

### Behaviour that changes for a user

`device: "gpu"` and `"gpu_only"` now run a locked hand on the GPU where they fell back or refused. `auto` keeps the CPU and says that locked
solves are not measured. Answers of unlocked solves do not change.

### Any number of players

The tables, the list of locked decisions, the check of the rows and their bounds are per decision and its player. No count of players is in them.

## 2. Preflop Monte Carlo

**Built.** `Plan` marks a decision with locked actions or a frequency target (`FLAG_GIVEN`). For every batch the host writes the strategy such
a decision plays, per hand class, where the regrets would be (`Decision::current`, the CPU engine's function), and one float more: how
often that class is explored (0 where the locks fix it, as in `McSolver::prepare`). The kernels read an offset and that float; the
rest of the walk is the same code. `check_out` compares the strategy of every update of such a decision with the row given, to the bit, before
anything of the launch is applied. The host applies the log with `Store::update` as before; the update of a frequency target is made
with the target's strategy at that entry, not the batch's.

**Failed before** (12 tests): the hand was "outside the kernel: node locks or frequency targets".

**Measured with the safe twin** (icm3_push_reg0125: 3-handed, 15 / 9 / 6 bb, ante 0.125 bb from every seat, from the stacks; 300,000 deals):
wanted 5 / 30 / 80 % jams, the CPU played 4.98 / 30.06 / 79.85 %, the kernel's twin 4.97 / 30.00 / 80.07 %. With the batch's strategy used for
the target's own updates (the plain way) it played 3.4 % for the 5 % and the test fails. Whole solves with every form of a lock
(`accuracy::locked_spots`) lie within the CPU's own run-to-run spread on both measures. On frozen regrets the kernel and the CPU's walk
agree within 5 standard errors on every EV, strategy and gain (`the_kernel_samples_what_the_cpu_samples`).

**A CPU behaviour kept as it is, for the owner to know:** where the locks leave one action free and the locked ones add up to less than 100 %,
the CPU still plays a random action about once in a hundred deals at 0 updates, once in 300 at 80,000 (`1 / sqrt(updates + 10,000)`), although
the hand has nothing to learn. A call that locks one of two actions (`{"action": "R1000", "range": "AA"}`) is this case for every hand but AA.
Only hands whose every action is locked are left out of the exploration. The GPU does the same.

## 3. Preflop enumerated engine

Nothing to build: a lock changes strategies, which stay on the CPU, and the device sums over the reaches that come out of them. Test
`locked_solves_with_the_twin_match_the_cpu` (the checked twin as the device; `locked_solves_on_metal_match_the_cpu` on a Mac): 3-, 4- and
6-handed, chip EV and ICM, both algorithms, locks after a solve and an unlock. EVs and exploitability within 6e-16 of the CPU's, the locked
strategies unchanged to the bit.

## 4. 3-way postflop

**There was a finished branch for this.** `theta-3way-nodelocks` (0807d55e5, 2026-12-23: reviewed, passed on an RTX A5000 and on Metal) never
reached main, and this branch's base has moved on (suit twins, tournament payoffs, terminals at once, bounds proofs). Taken from it, by hand,
because its kernel changes no longer apply: the best response that keeps locked rows (finding F1 of the reference solver), the timed unlocks
in both solve loops with the spike guard's new start, the checks of a lock's weights and of a save's, and their tests. **Do not merge both.**

**What is different here, and why.** It put the locks inside `rm` and `avg`. Since then `tie` copies one suit twin's strategy to the other after
`rm`, which would overwrite a lock on one twin: the CPU puts locks on after the tie, so here a kernel of its own does (`hold`). The
best response got one too (`hold_best`) instead of two more buffers for `up`, which has 22. Neither runs without a lock.

**A solve proves that it held its locks.** `held` runs at the end of every iteration and of every pass of values, on the rows those passes
read: each locked number, mixed with its place, is added up on the device, and the host compares the sum with the one from the game's own
locks. `hold_best` adds the rows it values a locked hand by to the same counter, and the host expects them after every best response: without it the device's gain
would count the lock's cost again and the solve run to its limit. `check_ignored_locks` plants the faults: locks never put on, one hand left out, one hand too
many, one number changed, an empty table, a best response without its locks at every depth and at one. Each is an error at the next wait, and the solve then starts again on the CPU (`gpu`) or fails (`gpu_only`).

**A CPU behaviour that changes:** a locked player's gain (`best_response_gain`) counts what its free hands and decisions could still win, no longer what
the lock costs it. River Ks7d2c9h4s (pot 1,000 units, player 0 locked to check): 240 units before, 0.005 now, and 0.005 by the independent reference
solver. 2-way solves have counted it so since 2026-12-22. `max_gain` of a locked 3-way solve can now reach its target.

**Checks on software Vulkan** (Mesa lavapipe, 4 cores; its double-float fails the probe, so `THETA_GPU3_DF=0`, compensated f32). After 3
iterations, largest difference of an EV or gain in % of the pot; "nudged": the CPU against itself with every regret moved by up to 1e-6 of its decision's
largest after each iteration.

| locked | GPU to CPU | CPU nudged | CPU without the lock |
|---|---|---|---|
| river, first decision | 0.000004 | 0.000014 | 104 |
| the same, half the hands | 0.000009 | 0.000019 | 53 |
| the same, 0 % and 100 % | 0.000002 | 0.000012 | 293 |
| river, a player everywhere | 0.000007 | 0.0012 | 132 |
| river, the last player everywhere, 0 % and 100 %, half the hands | 0.000089 | 0.24 | 158 |
| river, the deepest decision | 0.000004 | 0.000017 | 2.0 |
| turn, the first street, half the hands | 0.0077 | 0.0035 | 54 |
| turn, a player everywhere | 0.000002 | 0.0039 | 84 |
| reduced turn, both suit twins | 0.091 | 0.044 | 60 |
| reduced turn, one suit twin | 0.033 | 0.16 | 35 |
| river, ICM | 0.000007 | 0.000027 | 59 |
| river, bounties | 0.000007 | 0.0057 | 225 |
| turn, bunching (5 folded) | 0.0005 | 0.014 | 48 |
| river, 16-bit | 0.0005 | 0.0004 | 53 |
| river, low memory | 0.000003 | 0.00008 | 45 |
| river, a lock after 20 iterations | 0.0000004 or less | 0.000002 | 49 |

Two rows are above the plain bar of 0.002 %. The nudged CPU says why: locks make exact ties between two actions, and once rounding breaks a tie the hand
plays one of them. Single iterations from the same state (`check_lock_steps`) agree within 1e-5 of the decision's largest regret on the river and 6e-5
on the turn (at most 5e-7 of the tree's largest), the strategy sums to the bit.

**Refused before** (every one of these solves): "node locks run on the CPU (the 3-way GPU kernel has no locks yet)", "timed unlocks run on the CPU".

**The independent reference solver** (`reference::fuzz`, its switch `BEST_RESPONSE_HONOURS_LOCKS` now on): 392 random multiway spots on the CPU,
136 of them with nodelocks, and 28 random 3-way spots through the CubeCL kernels with 22 nodelocks: no mismatch; every regret and sum of a step
within 0.04 of its bar there.

**Metal.** The host code and its tests type-check for macOS. The three new shader kernels were compiled as C++ and gave a hand-worked
example's numbers and the host's proof. They have not been compiled or run by Metal. **Up to 3e1156ffa the file could not compile there:** `hold_best` used `alive` above its
definition, so no 3-way solve would have started on a Mac. Since then the whole file passes a C++ compiler's check (its two thread-limit attributes apart),
and `metal_source_tests` guards the order in every build (at first in GPU builds only). At e1a9eb1fc the file compiled on the Mac and all lock tests passed there, in
double-float. CI's macOS job now compiles it too.

## 5. For whoever measures and merges

- **Classes for `theta tune`** (another branch owns the rules): `preflop.mc/<players>/preflop/<size>/<payoff>/none/f32+locked+tree=<pushfold|raise>`, and
  3-way postflop solves with the extra `locked` (chip EV and tournament payoffs, by storage). Today `auto` looks at the number of decisions for 3-way
  solves, so theta-api asks `gpu_multiway_plan::auto_declines_locks` first and keeps a locked game on the CPU. A new rule for 3-way solves has to ask it too,
  or carry the class.
- **On the Mac:**
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib -- mc_gpu nash_gpu`,
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu --lib -- gpu3_ gpu_multiway --nocapture`,
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-api --features gpu --test gpu_multiway_locks --test preflop_mc_gpu -- --nocapture`.
  Then Monte Carlo deals per second **without** locks, this branch against main: every decision asks one more flag and selects its row and its exploration probability by it
  (`mc.metal`, `cubecl_backend.rs`).
- **On NVIDIA:** the same with `--features gpu-cubecl-cuda` (theta-preflop: `gpu-cubecl` and `THETA_CUBECL_RUNTIME=cuda`), tests `gpu3_cubecl`, double-float on (no
  `THETA_GPU3_DF`). Then the times: a 3-way turn and flop with one decision locked and with a player locked everywhere against the same tree
  unlocked (what `hold` and `held` cost: expected within noise for one decision) and against the CPU; preflop Monte Carlo deals per second of the
  `mc_gpu_bench` spots locked against unlocked (expected the same).
- **In CI** (`gpu.yml`, software Vulkan on Linux and Windows): the four `gpu3_cubecl_*` lock tests have a step of their own with `THETA_GPU3_DF=0` (64 s here
  under a load of 14 on 4 cores): without it lavapipe's double-float fails the probe, and they would skip and pass. `gpu_multiway_locks` runs with the API's goldens;
  there the operation refuses the device and solves on the CPU, which the test checks too. The plan's and the locks' host tests run in the 3-way step, the Monte
  Carlo lock tests in `preflop-mc` (Linux). In the 3-way step the same tests say "refused by the 3-way solver, skipped" with the probe's reason: double-float locks
  need a real card, so the Mac and NVIDIA runs above are their only test.
- **Still refused:** 2-way locks on 16-bit rows (the CPU refuses them too) and on device `both`; locks after the flop in a preflop Monte Carlo tree
  ("betting after the flop"); 4-way solves (no GPU solver).

## 6. Suites run

theta-preflop library (207 passed), its Monte Carlo and nodelock tests on the CubeCL kernel (lavapipe); theta-postflop: `multiway`, the reference solver and
its random search (CPU and CubeCL), ten integration tests of locks, bunching, saves and spikes, the 3-way CubeCL tests in compensated f32, the lock tests also with
`THETA_GPU3_FUSE=0`; theta-api: `golden_api`, `multiway_correctness`, `multiway_save`, `gpu_multiway_locks`, `preflop_mc_gpu` and four more; the CLI golden;
`check-arch.sh`, `check-windows.sh`, the path and secret scans.

**One test fails, and did before this branch:** `gpu3_cubecl_suit_twins_keep_one_strategy` with `THETA_GPU3_DF=0`, no lock in it: the low-memory gain is 0.9171 % of the
pot against a bar of 0.7131 %. The base 949fe178b gives the same numbers to the last digit. Without the variable it is skipped on lavapipe, so no CI job sees it.

**Without a GPU feature** `cargo test -p theta-postflop` and `-p theta-preflop` build and pass too (the first reader found that the former did not compile).

**Not run:** Metal, CUDA, double-float on any device, Windows, the whole workspace, any timing.
