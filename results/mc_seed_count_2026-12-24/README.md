# A reloaded Monte Carlo hand dealt the same hands again (2026-12-24)

Branch `theta-mc-seed-count`, from main 5b176dfe. CPU engine only. Found in the second review of `theta-preflop-mc-gpu-fixes`.

A later sampling of a hand mixes the deals so far into its seed, so that the same `seed` (1 by default, in every call) deals new hands. Two
places got that wrong. Neither makes an answer wrong on average; the repeated deals add no information, so the hand is less converged than its deal count says.

| what | before | now |
|---|---|---|
| `McSolver::run_seed` (several threads) | added the first decision's count and the solver's own, which are the same deals. Two samplings in one call (say `iterations` and a step), then save, `load` and sample: the third run got the second one's seed. With one thread per run exactly the same hands, with several the same generators | the larger of the two counts |
| `load` and a live session's run with `threads: 1` and no `rng_state` | the generator started from the seed alone, so every such call dealt the first run's hands again | `McSolver::call_rng`: the seed and the updates of all decisions (a branch solve does not reach the first one), after the call's `reset` |

Unchanged: a new hand's first run, the second run of a hand still in memory with `threads: 1` (its generator goes on), `rng_state`, branch solves on several threads (their own
count), and a hand reset to nothing, which starts like a new one. Changed: what the same seed deals in a later run on several threads and in a `load` or session run on one.
A count of deals is saved in single precision, so past 16.7 million deals an added run of a few deals can still meet an old seed.

**Tests**, both failed before: `no_two_runs_of_a_hand_deal_the_same_hands` (theta-preflop `audit_mc_seeds`: seven runs, three reloads, every seed and every EV sum differs; before, runs 2 and 3 were the same)
and `every_load_deals_new_hands` (theta-api `mc_load_seed`: `nash` and three `load` calls; before, the first `load` had the EV of the `nash` call, 982.36, to the bit).

**No bias**: heads-up at 10 bb (stacks 1,000, blinds 50 / 100, no ante, chip EV), both players locked all-in, 5,000 deals on one thread, then two `load` calls of 5,000 with the same seed, over seeds 1 to 100. The first player's mean EV is
999.27, 1,000.91 and 998.91 (exact 1,000 by symmetry, standard error 0.7), and the calls' EVs are uncorrelated: 0.10, 0.01, -0.03 (noise about 0.10).

**Goldens**: none moved, so none was recorded again. No recorded case samples a hand further without `rng_state` in a way the fix touches.

**With `theta-preflop-mc-gpu-fixes`**: the two merge without a conflict in either order. The GPU path (`mc/gpu.rs`, `run_gpu_partial`) already counts by the rule `run_seed` has now, written out a second time;
once both are in, that block can become `self.run_seed(seed)`, with the same values. The GPU never uses a call's generator, so `call_rng` does not touch it.
On a trial merge of the two these pass: the seed tests, theta-api's `preflop_mc_gpu` and its `nash` unit tests (live sessions against the working file with them).
It also merges, one at a time, with each of the eleven branches ready on 2026-12-24.

**Checks run**: theta-preflop, theta-api (golden_api with it), theta-cli, theta-server, theta-study, theta-hrc, theta-save, theta-play, theta-library, theta-history, theta-script; after the last
commit, which only moves a function, the seed and live-session tests again; `pre-ci.sh` with clippy; check-docs. `sigint_writes_the_hands_with_changes` fails only from a background shell
and passes in the foreground. Not run: theta-pio, theta-postflop and the other crates that this does not reach, public CI, a Mac.
