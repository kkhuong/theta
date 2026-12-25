# Merge 7 of the series, 2026-12-25

On merge 5 (`../merge_2026-12-25-5`). Linux x86-64, 4 cores shared with other work, `fast-test` profile, CPU only.

## Written before the first merge

What comes in: the preflop fold bias (`theta-preflop-fold-bias`: a fold and a call are weighed by the same folders; the owner approved it after seeing its table) and
the suit check (`theta-suit-check`: a measuring walk compares suit twins and walks a left-out card on its own where they differ). Then what their reviews found, (a) to (g) below.

### What meets without a git conflict

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| fold bias, errors with a code (merge 5) | `set_bunching` moved to `nash/folded.rs`; its GPU refusal there is the old bare text: the app shows no sentence. Git shows a conflict in `nash.rs`, but not what to carry over | read; the text is the same, only the code is lost, no test |
| fold bias, a nodelock read without an iteration | the tilts are new, the showdowns' tables old: EVs of two strategies in one answer (a) | a new test; `a_lock_moves_the_tilt` compared the tilts only and could not |
| fold bias, `best_response` after a nodelock in one list of steps | the same, in the middle of the list | a new test |
| fold bias, live sessions, player models, trust the read | they end in `run_nash` or in an iteration, or not: every caller of `lock`, `set_strategy`, `lock_strategy` read | read |
| fold bias, range plots | right, but each class set refreshes every tilt below (b) | a count of refreshes |
| fold bias, HRC mode / bunching off / two players | the refresh must do nothing there | `heads_up_is_unchanged`, `off_again_is_plain`, `nash_fixtures`; a new test compares bits |
| fold bias, postflop spots taken from a preflop solution (bunching is on by default there since merge 4) | the folders' ranges and the two live ranges move, so do postflop goldens that start from an enumerated solve | every golden suite; each that moves is traced |
| suit check, `node_values.rs` (merge 4 moved `node_hand_values` out of `solver.rs` and split it in chips and payoff units) | git offers the old function back; the new one keeps `br_walk` with a bare flag. It would not compile: not silent | the compiler |
| suit check, `why_walk.rs` with marginal bunching (merge 4) | the batched walk copies twins and does not ask | not covered: named in USAGE (g), as in the branch |
| suit check, `node_equity` (merge 4) | nothing: it deals every runout itself, no card is left out | read |
| suit check, marginal bunching by default | `verify_twins` compares the weights of twin boards bit for bit; weights that differ in a last bit would refuse every reduced spot with bunching | `twins_check bits` (marginal, separable, exact), `bunching_default_fixed`, golden `my_hands` |
| suit check, `restore_bunching` (merge 4: a save's weights) and "no hands can be dealt" (merge 5) | the check must run after `any_deal`, for `restore_bunching` too, and an error must leave the game as it was | `no_deal.rs`; the branch's flipped-bit test |
| suit check, t^4 on flops | a new kernel that forgets the tie would now be measured rightly, more slowly: `left_out_walks` counts | the branch's tests with t^4 (new) |
| suit check, saved predictions (`pred`, `acc`) | `install` has two lists over the decisions, git conflicts (d) | `save.rs` tests |
| suit check, compact_avg | `copy_framed` gave left-out turn cards no sums on a flop: fixed on the branch, and merge 5 sets the averages of a tree expanded in mid-solve | `compact_sums_survive_isomorphic_expansion` |
| suit check, dead-card rivers with bunching | built one by one before the weights go in, then checked | the branch's tests |

### Written twice

- The bunched tables' folders and the tilts' folders (two walks; `the_tilt_knows_the_tables_folders`).
- Normalising a strategy: `solver::normalise` (times 1/t) and `fast::average_into`, `simd`, `multiway`, `save`, `warm` (divide). Only the first can turn a tiny sum into infinity (f).
- Rounding into 16 bits outside an iteration: `store_numbers` ties equal twins again, the branch without sums beside it did not (e).
- `1 / scale` of the 8-bit rows: `fp8.rs` three times and the GPU kernels; read for (f).

### Goldens expected to move

`ops_json` and `operations.md` (the `bunching` description). The seven theta-api and two theta-cli goldens of the fold bias branch come recorded; `study_modes` was also moved by merge 5, so it is
recorded again if the two do not add up. Everything else is traced before it is recorded. Bits of postflop solves: none (`twins_check bits` against merge 5).

### Written before merge 6 came in (`theta-merge-20261225-gpu` fc11f750b)

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| suit check, a GPU's rows read back into a reduced game | the kernels tie twins by their own orbit table; one that left them a bit apart would now be measured rightly but at up to a full tree's cost on every check, and nobody would see it | `left_out_walks` is 0 after a CubeCL solve of a reduced tree (new assertion; the same on Metal, owed) |
| suit check, payoffs counted from losing the pot (also on the GPU) | nothing: the f32 walks take the payoffs of the game, the f64 walks chips, as before; merge 6 does not touch `solver.rs` or `save.rs` | read; `twins_check bits` |
| suit check, 3-way tournament payoffs and bunching on the GPU | the final figure is the CPU's 3-way walk, which copies twins and does not ask | not covered: USAGE names 3-way solves (g) |
| `normalise` (f) | the kernels regret-match on the device, where a subnormal sum can be flushed to 0 (a uniform row); the CPU's walks divide. Older than both branches | the agreement tests of each kernel |
| fold bias, FGS on the GPU | none: FGS values the hands to come with ranges and tables of its own; the tilts weigh decisions of this hand. The refresh without an iteration (a) asks the device nothing | `fgs_batch`, `nash_fgs_depth1`, the FGS kernels' reference tests |
| fold bias, `device: gpu` with bunching | `set_bunching` moved to `folded.rs`: its refusal of the GPU has to be the one with a code | read |
| a save checked before the solve (h), FGS on the GPU | the check comes after the tree is built, so after FGS's work: a wrong folder is said late, nothing is lost | read |
| texts of `device`, of `bunching` | `ops_json` from both sides | recorded again; only those texts |

---

## What merged, in order

| Branch | Commit | What it brings |
|---|---|---|
| `theta-merge-20261225-5`, `-5b` | fa7fc86a5, 0c72523e0 | the end of merge 5 |
| `theta-preflop-fold-bias` | 2538165b9 | the enumerated engine weighs a fold and a call by the same folders (the owner approved it after seeing its table) |
| `theta-suit-check` | 82f187c3d | exploitability and EVs are true also where suit twins play differently |
| `theta-merge-20261225-gpu` | 770f8d383 | merge 6: the GPU kernels, 3-way tournament payoffs and bunching, FGS on the GPU |

Conflicts git showed: `nash.rs` (`set_bunching` lives in `folded.rs` now, with merge 5's coded GPU refusal), `bunching.rs`, `save.rs`, `solver.rs`, `why_walk.rs`, `ops_json`. It did not show that `node_values.rs` needed the check too.

## Fixed in the merge

| | Fault | Now | Test |
|---|---|---|---|
| a | a nodelock read without an iteration had the showdown tables of the strategies before | `run_nash` ends with a refresh, a `best_response` step begins with one (`theta-api/src/nash/session.rs`) | `a_nodelock_read_without_an_iteration_knows_its_folders`, `a_lock_moves_the_tilt` |
| b | range plots brought every tilt up to date after each of 169 classes | once (`Solver::set_class_strategies`) | `a_whole_strategy_refreshes_the_tilts_once` |
| c | two sentences of the fold bias README | corrected there | - |
| e | a file opened in 16 bits without sums set twins apart, where regrets are rounded at random (`THETA_STOCHASTIC_ROUNDING=1`; by default they go to the nearest code and stay equal) | `save.rs`, `install_one` | `tests/rounding_twins.rs`; the first test ran with the default and could not fail |
| f | sums below 2.9e-39 made `results_line` NaN | those hands are divided; all others keep `x * (1/t)` and so their bits. `1 / scale` of the 8-bit rows (`fp8.rs`, the kernels) gives the largest code there, never NaN: left | `tiny_sums_are_shares_too` |
| h | saving a compact solve as `.cfr` panicked and lost the tree; so did a 16-bit one | compact is refused before anything is touched; 16 bits are written | `a_cfr_of_every_storage_or_a_refusal_that_keeps_the_tree` |
| h | an error of the save after a solve threw the solve away, the solve cache's own file included | checked before the solve; after it, the next section | `a_save_that_fails_loses_no_solve` |
| i | the app compared the full-precision size with the free memory | the storage that is used (`postflopform.js`, `treeSize`, `treeFits`) | `postflop_form.mjs` |
| j | an event nobody heard | gone | `problems.mjs`: every event has a listener |
| k, m | GPU scripts | `flop_default_weight` in the session; the barrier timing builds on a Mac and finds its Python | dry run with a Mac's names |
| l | a GPU failing under `gpu_only` had no sentence in the app | `said::gpu()` | `tests/gpu.rs` (needs a GPU) |
| | the trust readout before the flop used the mixture's showdown tables (0.002 to 0.003 chips on a 12bb spot) | each number has its own | `the_readout_knows_what_each_type_folds` |

## Who reads a file after a save

The first form of (h) turned the error into a warning, and three readers went on to the file: the independent reader found that the cache kept an older hand's file as this answer's. One mark now
(`save_error`, `theta-runtime/src/unsaved.rs`), one question (`unsaved::why`).

| Reader | When the file was not written |
|---|---|
| solve cache | keeps neither the answer nor a file; its own file failing costs the caller nothing |
| fast packs | the spot failed |
| live Monte Carlo session | ends with the reason; an autosave during a run that failed no longer counts as written |
| the solve cache, when a new answer cannot be stored | the older answer, its tree and its pin stay: everything is written beside its place first (`files::Staged`); a temporary file of another process is left alone for an hour |
| a pack's pin | whole or an error, on a hit too; an answer the cache had is pinned; a call whose answer is not kept is refused before it is solved |
| a file that is replaced (`files::copy_whole`, `write_over`: a cached answer's, `.cfr` and its settings, `duplicate_hand`) | the older one stays whole; both need room for a moment |
| the app, every call and job | one check in `api.js`: nothing shown, deleted or called saved |
| `theta` | status 1 after the answer |
| MCP, the server | the answer with its warning |
| reports, exports, `postflop_save`, ladders, live `/save` | an error, as before |
| a call that only writes (a copy of a 3-way spot, a viewer file) | an error |

## Goldens

| Golden | Why |
|---|---|
| `ops_json`, `operations.md` | the `bunching` description; merge 6's device texts |
| `gui_nash_session` | (b): one plot, the small blind's EV by at most 0.0000086bb |
| `study_modes` | the fold bias branch's numbers and merge 4's texts: the 13 lines by which it differs from that branch are bunching's reason and a pack's description |

## Known, not changed

- Files still written in place by others, for a later branch: hand configs (`theta-api/src/nash/handconfig.rs`), uploads (`theta-server/src/files.rs`), then the rest.
- A replaced file does not keep its owner, group, access lists or hard links (`files::over`). It is put on the disk before it takes the older one's place, which costs a wait for the
  disk; a file that is new does not wait.
- The new tree of an answer and its entry are two renames: where the second fails (Windows, a program that holds the entry) the older entry no longer fits its tree and is solved again.
- The 3-way page shows an error, not the answer, where a finished solve's file fails: its Sims screen reads every decision from that file, and the server keeps no 3-way game after a call. Showing
  what there is and saving again needs the server to hold the game: a design of its own.
- During a range plot of a player who folds before a showdown, the showdowns' tables stay those of the solve; only the tilts follow.
- A Monte Carlo or 3-way solve whose file fails is answered, but its tree is gone with the call; a live session with exact flop values loses the hand.
- `.cfr` could hold a compact spot's last iterate now (`ActionNode::sums`); it stays refused.
