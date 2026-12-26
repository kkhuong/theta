# Merge of 2026-12-24, the third

Base: main c97798de7. Linux x86-64, 4 cores shared with other work, `fast-test` profile. CPU only.

## What merged, in order

| Branch | Commit | What it brings |
|---|---|---|
| `theta-continuation-dead-sb-review` | 58e5a3779 | the `continuation` payout model plays the hand after a busted big blind with a dead small blind |
| `theta-cpu-speed-arm64` | 6a46fdff2 | the faster river walk tuned for arm64, **on by default there, Apple silicon included** (decided by the owner); an old tuning file is measured again |
| `theta-preflop-fuzz` | 9c2196dfb | ten bugs of the preflop engine found by random search, bad amounts refused with a reason |
| `theta-fine-amounts` | 8041ff149 | amounts finer than a hundredth of a chip are played exactly (big blind 1 with ante 0.125 is 100 with 12.5) |
| `theta-tda-reopen` | 2336a2a4e | who may raise again after short all-ins: **the TDA's rule** (decided by the owner); one switch, `TDA_RAISES` in `theta-runtime/src/rules.rs` |
| `theta-tda-reopen-review` | 1d02abca9 | one more section of that review. Neither branch holds the other: they part after f5070c1b6 |
| `theta-averaging-default` | bbcb50f75 | **t^4 averages by default in 2-way solves that start on the turn** (decided by the owner); flops, rivers, 3-way and Play keep t^2 |

`theta-fine-amounts`: its independent review found the design sound and four small faults, all fixed (d21676dae); it does not say READY, and that commit is unread.

## Conflicts

Kept: both sides, everywhere. Those that are more than formatting:

- `docs/PLATFORMS.md`: arm64's river walk is on by default; the item on AVX lanes stays.
- `theta-study/src/equity.rs`: FGS's automatic depth and the checks on bounties and the next level; `into_model` takes the players and how finely the hand is counted.
- `theta-study/src/spots/icm.rs`: the seated table of main in the counts of `theta-fine-amounts`. **New code:** `amounts_of` also counts every stack of `table_stacks`, and the effective stack where it is nobody's
  stack; the solve cache's mark reads the same list. Neither branch could have it.
- `theta-postflop/src/multiway/payoff.rs`: `PayoffModel::new` gets the units of a chip. Without it chip EVs of a finely counted 3-way pot are wrong, and Git reports nothing (found by that branch's review).
- `theta-api/src/nash/live.rs`: both branches added the warning about rounded amounts to live sessions; it is said once. Its test uses a seventh of a chip, as an eighth is exact now.
- `theta-api/src/nash/args.rs`: a line somebody played keeps its raises (`raise_as_given`), in the hand's own count.
- `theta-postflop/src/save.rs`: a save can carry both marks, dead-card rivers and the averaging weight. `multiway/save.rs`: both refusals.
- `nash/bunching_tests.rs`: both sides' tests of the loose check.
- Without a conflict, for the compiler: `chip:` and `grain:` in tests and examples that came from the other side.

## Goldens

| Golden | Why | Checked |
|---|---|---|
| `postflop_save_load`, `postflop_solve_node`, `study_modes` | turns average with t^4 | the same bytes as `theta-averaging-default` recorded. After the same number of iterations 0.031 % of the pot in place of 0.051 %; 62 iterations in place of 77 to the 0.5 % target; game values move by at most 0.013 (pots of 20 and 100) |
| `nash_pushfold_bunching` | ante 0.125 with big blind 1, no longer 0.13 | the same bytes as `theta-fine-amounts` recorded |
| `ops_json` | recorded again here: `cfr_variant` has `auto` (default), `dcfr-g3`, `dcfr-g4`; the text of `device` names them | nothing else in it differs from main |

No golden moved through the merges themselves, that is, beyond what one branch had recorded alone.

## Two features, each right alone

Pairs of these branches, and with what main has since the last merge, that meet in the same code.

| Pair | Test |
|---|---|
| fine amounts, TDA rule (preflop, one and two short all-ins, both engines) | `theta-api/tests/merged_pairs.rs`, `an_all_in_half_a_hundredth_short_does_not_reopen`: an all-in of 2.995bb over a raise to 2bb was counted as 3bb and reopened the betting |
| fine amounts, TDA rule, 3-way after the flop | `a_3way_all_in_half_a_hundredth_short_does_not_reopen` |
| fine amounts, continuation with a dead small blind; with seats and FGS; with ICM | `a_seated_table_in_fine_amounts`: equal to the last bit to the table in chips 100 times larger |
| fine amounts, an effective stack that is nobody's stack | `an_effective_stack_finer_than_the_table` |
| fine amounts, 3-way ICM, FGS and chip EV net of a baseline | `fine_amounts_more.rs`, `three_way_postflop` |
| t^4, dead-card rivers, nodelocks, f32 and 16-bit | `theta-postflop/tests/averaging_pairs.rs`, `dead_rivers_and_nodelocks_under_t4`, against the tree written out and against t^2 |
| t^4, dead-card rivers, saves | `a_save_keeps_dead_rivers_and_the_weight` |
| t^4 or t^2, dead-card rivers, head starts | `a_head_start_between_trees_with_dead_rivers` |
| t^4, ICM, fine stacks, nodelocks, head starts, through the API | `a_default_turn_locked_and_edited` |
| t^4, the river walk by lanes (arm64's default) | `river_phases.rs`: every CFR variant with the walk on and off, bit for bit |
| TDA rule, random search | `preflop_fuzz.rs`: the reference follows the TDA |
| the fixes of the random search, dead small blind | `preflop_fuzz.rs` (`fgs`, dead blinds) and `continuation.rs`, `only_a_busted_big_blind_leaves_a_dead_small_blind` |

**Not covered by a test with both on:** t^4 with nodelocks and dead-card rivers together on a GPU (`turn_default_weight` has t^4 with each payoff, storage and one nodelock on the GPU; it needs one). The `continuation` model is a little off where its
grid does not divide the chips; that is known, on main too, and its fix is another branch.

Undoing the TDA rule: the switch is as it was. Reverting its commits now stops at one line of code and at its own tests; what to do is in `results/tda_raises_2026-12-24/README.md`.

Tried with `TDA_RAISES` off on the merged tree: the six tests that note names fail, the pair tests above and the quick random searches pass.

## Gates

| Gate | Result |
|---|---|
| CPU suite, whole workspace but `theta-check` (`cargo test`, crate by crate; nextest is not installed here) | 2,063 passed, 1 failed, 45 ignored, on ffa234b10; theta-preflop, -cli, -server and the small crates partly on the next commit, which changes one test and a note |
| that one failure | a test written in this merge (`a_session_says_which_amounts_were_rounded`) expected an eighth of a chip to be exact in HRC mode, which rounds it on purpose; corrected, then passed with the other live-session tests (13 of 13). Test code only |
| Doctests | exit 0; the workspace has one, ignored |
| `check-arch.sh --strict`, `check-docs.sh`, `docs/operations.md` against the program | pass |
| `pre-ci.sh` with clippy | pass; its warnings are rustfmt on files of the branches, and the reminder about goldens |
| secret-scan, path-scan on the range | clean |
| Type-check with `gpu-cubecl`, all targets, of theta-postflop, -preflop, -study, -api, -cli | no error, no warning |

**Not run here:** Metal, CUDA, Vulkan (no GPU and no software one on this machine), arm64, macOS and Windows (not type-checked either), theta-check, the app in a browser, `phase_grid` on the merged tree, Miri,
AddressSanitizer, Kani, timings. Owed on a Mac: `turn_default_weight` and theta-postflop's `averaging` (t^4 on Metal), `nash_gpu`, the 3-way GPU tests.

## Commits nobody but their author has read

- `theta-preflop-fuzz`: 645c2057f, 948b0674e, 17fff10fe (the second review's own: the bound of the bunching check, a class without a value).
- `theta-fine-amounts`: d21676dae (the review's four fixes).
- `theta-tda-reopen`: 2336a2a4e (a recorded raise stands if either rule allows it).
- This merge: the resolutions above, above all `spots/icm.rs`, and the two new test files.
