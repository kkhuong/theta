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
everywhere), so its gain is what the lock costs it. On the GPU: one more pass over the strategy rows, after `rm` / `avg` and `tie`. Nothing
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
| timed unlocks (`until`) | the loop on the GPU does not lift a lock | refused as before, with the reason |
| write-back and saves | regrets and sums go back; the lock stays in the game | test: write back, go on on the CPU, against the CPU alone |
| WARP's compiler (2-way: locks and a reduced tree in one kernel) | here a lock is a small kernel of its own (3-way) or no new branch in a loop (Monte Carlo: an offset) | to be run on Windows |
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
wanted 5 / 30 / 80 % jams, the CPU played 4.98 / 30.06 / 79.85 %, the kernel's twin 4.97 / 30.00 / 80.07 %. Whole solves with every form of a lock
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
