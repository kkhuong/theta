# A reloaded Monte Carlo hand dealt the same hands again (2026-12-24)

Branch `theta-mc-seed-count`, from main 5b176dfe. CPU engine only. Found in the second review of `theta-preflop-mc-gpu-fixes`.

A later sampling of a hand mixes the deals so far into its seed, so that the same `seed` (1 by default, in every call) deals new hands. Two
places got that wrong. Neither makes an answer wrong on average; the repeated deals add no information, so the hand is less converged than its deal count says.

| what | before | now |
|---|---|---|
| `McSolver::run_seed` (several threads) | added the first decision's count and the solver's own, which are the same deals. Two samplings in one call (say `iterations` and a step), then save, `load` and sample: the third run got the second one's seed. With one thread per run exactly the same hands, with several the same generators | the updates of all decisions, which the file has too (the review below; first the larger of the two counts) |
| `load` and a live session's run with `threads: 1` and no `rng_state` | the generator started from the seed alone, so every such call dealt the first run's hands again | `McSolver::call_rng`: the seed and the updates of all decisions (a branch solve does not reach the first one), after the call's `reset` |

Unchanged: a new hand's first run, the second run of a hand still in memory with `threads: 1` (its generator goes on), `rng_state`, the first branch solve of a decision that learnt nothing, and a hand
reset to nothing by a call of its own, which starts like a new one. Changed: what the same seed deals in a later run on several threads and in a `load` or session run on one.
A count of deals is saved in single precision, so past 16.7 million deals an added run of a few deals can still meet an old seed.

**Tests**, both failed before: `no_two_runs_of_a_hand_deal_the_same_hands` (theta-preflop `audit_mc_seeds`: seven runs, three reloads, every seed and every EV sum differs; before, runs 2 and 3 were the same)
and `every_load_deals_new_hands` (theta-api `mc_load_seed`: `nash` and three `load` calls; before, the first `load` had the EV of the `nash` call, 982.36, to the bit).

**No bias**: heads-up at 10 bb (stacks 1,000, blinds 50 / 100, no ante, chip EV), both players locked all-in, 5,000 deals on one thread, then two `load` calls of 5,000 with the same seed, over seeds 1 to 100. The first player's mean EV is
999.27, 1,000.91 and 998.91 (exact 1,000 by symmetry, standard error 0.7), and the calls' EVs are uncorrelated: 0.10, 0.01, -0.03 (noise about 0.10).

**Goldens**: none moved, so none was recorded again. No recorded case samples a hand further without `rng_state` in a way the fix touches.

**With `theta-preflop-mc-gpu-fixes`**: the two merge without a conflict in either order. The GPU path (`mc/gpu.rs`, `run_gpu_partial`) has a rule of its own, which stays: it counts the first
decision, which every GPU deal goes through, and its generators have an index no CPU thread has, so the two never share a stream. The GPU never uses a call's generator, so `call_rng` does not touch it.
On a trial merge of the two these pass: the seed tests, theta-api's `preflop_mc_gpu` and its `nash` unit tests (live sessions against the working file with them).
It also merges, one at a time, with each of the eleven branches ready on 2026-12-24.

**Checks run**: theta-preflop, theta-api (golden_api with it), theta-cli, theta-server, theta-study, theta-hrc, theta-save, theta-play, theta-library, theta-history, theta-script; after the last
commit, which only moves a function, the seed and live-session tests again; `pre-ci.sh` with clippy; check-docs. `sigint_writes_the_hands_with_changes` fails only from a background shell
and passes in the foreground. Not run: theta-pio, theta-postflop and the other crates that this does not reach, public CI, a Mac.

## Review (2026-12-24, of 63beb7d3)

By a separate session that did not write it (session_01NocKKMhQE4YpMa8DuawhYj coordinates). Both fixes are right. Without the rule in `load` `every_load_deals_new_hands` fails; without it in a
live session five tests that hold a session to the working file fail. Three more ways to deal old hands were open; the first two were seen in failing tests, the third follows from the seeds and has a test that fails without the fix:

| finding | now | test (`audit_mc_seeds`) |
|---|---|---|
| A call on one thread counted the updates of all decisions, a run on several threads the deals. Heads-up push or fold with both all-in a deal is two updates: 20,000 deals, `load` on one thread, `load` on several, and the third call dealt the second one's hands (its first thread) | one rule for both, the updates of all decisions (`run_seed`; `call_rng` is built on it) | `one_thread_and_several_in_turn_deal_new_hands` |
| A reset within a call (deals, nodelocks, `reset: all`, as many deals again) clears the decisions' counts, not the solver's, and a file has the former only: after `save` and `load` the run after the reset was dealt again. The GPU path had it too (fixed on `theta-preflop-mc-gpu-fixes`) | right after a reset the solver's count is mixed in apart from the updates | `a_reset_and_a_file_do_not_bring_a_seed_back` |
| `solve_branch` on several threads mixed in its decision's count the way a run mixes in the hand's | apart from it (`branch_seed`) | `a_branch_solve_has_no_runs_seed` |

**Checked and right**: a hand's first run is unchanged (the goldens too). Different counts always give different seeds (the mixing is one to one); two user seeds or two threads meet with a chance of about one in
2^64. A cancelled run counts the deals it did, and the chunks of a watched run each count the ones before. GPU and CPU runs in turn have generators of their own.

**The single-precision limit** does not matter in practice. A count can only stand still when a whole run is no longer than half the gap between neighbouring numbers: 1 deal past 16.7 million, 4 at
100 million, 32 at a billion, and since the review this must happen at every decision at once. An exact count would need a new field in the file, for no gain.

**Left as it is**: the first `solve_branch` of a decision without updates starts from the call's seed, so it sees the cards of the hand's first run. That decision has learnt nothing from them, so nothing counts twice.
Pruning or replacing an action can lower the count of updates; meeting an old one then takes chance. On several threads the updates depend on how the threads interleave, so a later run's seed does too; such runs were never repeatable.

**The review's fixes are its own commits after 63beb7d3. Nobody else has read them.** They change what a later run deals, not a first one.

**Checks**: merged with `theta-preflop-mc-gpu-fixes` and `theta-cache-key-device` onto main 5b176dfe8 (no conflicts), the whole CPU workspace suite passes from the foreground (221 test programs, 1,797 tests passed, none failed, `golden_api`
included, no golden moved). theta-preflop and theta-api type-check for macOS and Windows with the GPU features, the only warnings main's. Clippy has nothing on the changed lines; check-docs and both scans are clean; `check-arch.sh --strict` finds nothing, on this branch and on the
merge of the three. **Not run**: this branch's suite by itself (its seed tests
only), public CI, a Mac.
