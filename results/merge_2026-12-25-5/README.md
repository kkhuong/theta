# Merge 5 of the series, 2026-12-25

On the sixth merge of 2026-12-24 (`../merge_2026-12-24f`). Linux x86-64, 4 cores shared with other work, `fast-test` profile, CPU only.

## Written before the first merge

What comes in, in this order: t^4 averaging by default on 2-way flops with one pot or more behind (`theta-averaging-flops`); an option, off, that keeps positive regrets whole
from an iteration on (`theta-late-jumps`); errors with a code, a field and a sentence, spots that cannot be dealt refused, ranges with a typo refused (`theta-clear-errors`,
`theta-pio-go-no-deal`); two studies (`theta-tree-menu-flops`, `theta-averaging-flop-check`); a heading's height and two page checks.

### What meets without a git conflict

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| t^4 on flops, bunching by default | a flop with a seating is solved with the marginal weights and t^4 for the first time by default; a WHY's private copy or a head start falls back to t^2 | `flop_default_weight` (nodelock and bunching), `bunching_default_fixed`, golden `my_hands` |
| t^4 on flops, model reports (`compact_avg`) | the storage has averages but the save's rule for the weight says it has none | read `spots/weight.rs`; `the_automatic_variant_goes_with_every_storage` |
| t^4 on flops, dead-card rivers and suit twins | answer and accuracy wrong together | `a_t4_flop_reaches_its_target_with_the_gain_true`, the reference solver |
| t^4 on flops, the random search against the reference | the reference takes a weight of its own | theta-postflop's reference tests |
| t^4 on flops, texts | the app, the schema, solver.md, USAGE still say "t^2 on the flop" | a search for "t^2", "t²", "dcfr-g4"; nothing else notices |
| t^4 on flops, answers that do not say the weight | the ladder's rows, the trust sweep's points, an opened save | a test for each |
| the regret hold, t^4 | the loops of t^3 / t^4 make a kernel of their own; the hold set on the game is not in it: the option does nothing | `regret_hold_starts_at_its_iteration` |
| the regret hold, a head start or a rebuilt tree | the option is lost with the old kernel | read |
| the regret hold, a GPU | solved without it | both GPU plans refuse it (tested) |
| cannot-be-dealt check, bunching by default | the check runs before the folds taken from the seats are known, or after the weights have been counted (slow, and a panic or an answer first) | `no_deal.rs`, with the seats' folds |
| cannot-be-dealt check, exact by itself on narrow rivers | exact refuses with another text, or falls back to marginal and answers | `no_deal.rs` |
| cannot-be-dealt check, HRC mode, saves, reports, patterns, My Hands | one way in without the check | `no_deal.rs`; reading every caller of the folds |
| ranges with a typo refused, the new app's operations (player models, packs, report queue) | a range that used to pass is refused, or passes unread | `range_typos.rs`, golden_api |
| "AK-A8" read as Pio reads it | a golden or a preset holds the old reading | golden_api; any golden that moves is traced |
| a fault kept by its text, bunching's new refusals | the app shows the text without a sentence: right, only less helpful | `problems.rs` |
| app: `named()` / `data-arg`, the new form controls | a field at fault that is not outlined | `problems.rs`, page smoke |

### Written twice

The rule for t^4 (`CfrVariant::automatic`) in words: the app's tooltip and Advanced settings, the schema of `cfr_variant`, USAGE, solver.md, both READMEs. The hold: `variants.rs` for 2-way (the loop of plain DCFR in
`solver.rs`, the general kernel, the t^3 / t^4 loop), `multiway/solver.rs` for 3-way. "No hands can be dealt": the search over cards (`theta-cards/src/deal.rs`) and the count of
deals (`theta-postflop/src/bunching.rs`); both must refuse.

### Goldens expected to move

`my_hands`, `my_hands_icm`, `postflop_report`, `postflop_report_settle_off`, `postflop_turn_cards` (t^4), `ops_json` and `operations.md` (texts), and what "AK-A8" moved on its own branch. Anything else is traced
before it is recorded.

---

## What merged, in order

| Branch | Commit | What it brings |
|---|---|---|
| `theta-averaging-flops` | 032368308 | **t^4 averages by default on 2-way flops with an SPR of 1 or more** (decided by the owner); a save goes on with the weight it was started with |
| `theta-late-jumps` | 2d969d066 | an engine option, off, that stops discounting positive regrets from an iteration on; its measurements |
| `theta-clear-errors` | 565d5950f | errors with a code, a field, a sentence and what to do; spots in which no hands can be dealt refused; ranges with a typo refused; "AK-A8" and "AK@25" as Pio reads them |
| `theta-pio-go-no-deal` | e8eb913bd | the Pio command `go` refuses such a spot too |
| `theta-tree-menu-flops` | 8ed04cb24 | a study and its example `tree_menu`; no product code |
| `theta-averaging-flop-check` | 70640d153 | results only (all but one ledger row was here through the first branch) |
| `theta-app-parity`, two commits | 4a4183460, a22f527dc | the Advanced heading 44 px high on a phone; two page checks |
| `theta-merge-20261224f` | d7e0cd991 | its last commits: CubeCL on WARP refuses bunching |

## Decided while it was built (the owner, 2026-12-25)

- **A `.cfr` that does not say how it was averaged is solved again with the default**, not with t^2: t^4 on turns and on flops with an SPR of 1 or more, t^2 else; without averages where its settings choose a storage without them. No averages can
  mix: Pio's format keeps no regrets, a loaded `.cfr` is at iteration 0 and the first iteration multiplies the file's sums by 0, under every weight. The ways on from one: `resolve: true` builds the spot anew; a nodelock, a trust sweep, a ladder and more
  iterations go on in the loaded tree from iteration 0; a head start carries regrets only (none here); WHY's copy solves anew; a report or a pack opens it by the same loader; a spot put aside to disk and read back is still at iteration 0.
  The tree read from a `.cfr` always holds averages, so going on in it takes the default weight also where the spot was solved in a storage without them (also with a note that says so: a last iterate has no weight to keep).
- New `.cfr` saves always note the weight (before: only another one than t^2), so "no note" means an old file. As opened, such a file's answer names no weight, and saving it again does not invent one.
- Texts a user reads say SPR, not "pots behind".

## Faults that only the merged tree had, or that the conflicts would have made

| Features | Fault | Fix, test |
|---|---|---|
| the regret hold, t^4 | the option did nothing: `iterate` lends its kernel out, and the t^3 / t^4 loop reads the game's | `variants.rs`; `regret_hold_starts_at_its_iteration`, now also in 16 bits and through the general kernel |
| cannot-be-dealt, bunching by default | the check knew no folded players until their cards were counted, after exact had been tried | `spots/setup.rs`: by the cards alone, before `bunching::settle`; `no_deal.rs` |
| a range with a typo, 3-way with folds | the folds' measure reads the ranges first and gave the bare text | one reader with the field's name (`postflop/multiway.rs`, `range_of`) |
| errors with a field, the new app | two ways to mark a field (`arg` and `field`); the 3-way page, the payout form and the settings used the old one | a `Problem` has both names, `showProblem` opens Advanced settings too; `problems.rs`, `payouts.rs`, `page_settings.rs`, `multiway_form.rs` |
| errors as sentences, the 3-way page | "The app has no page for these yet", "a postflop spot does not say who sits where": both untrue since the new app | `fault/said.rs` |
| errors as sentences, the preflop GPU | the refusals had moved to `nash/gpu.rs`, `mc/gpu.rs`: without a code | wrapped there |
| spots in the preflop form | the branch's side would have rounded stacks to a hundredth of a big blind again | `postChips` kept |
| "same card twice", unread parts | "AsAs" was dropped with a warning; it is no hand, so a solve refuses it now | read |

Also: a tree expanded in the middle of a solve drops what a predictive variant kept between iterations (it lay by child position; `an_expanded_tree_drops_the_predictions`); the tests of model reports' memory are in the group of heavy tests;
ladder steps, trust levels and an opened spot name their averaging weight (`cfr_variant`).

## Goldens

| Golden | Why | Checked |
|---|---|---|
| `my_hands`, `my_hands_icm`, `postflop_report`, `postflop_report_settle_off`, `postflop_turn_cards` | t^4 on flops | the five expected, no other solve moved |
| `postflop_save_load` | an opened turn names `dcfr-g4` | four added lines, no number |
| `golden_formats`, `cfr.write.sidecar.averaging` | the settings file of a `.cfr` always says how it was averaged | pinned on its own; the rest of the file still has the digest pinned before. An older Theta reads the file as untyped JSON and ignores the note (read) |
| `postflop_locks`, `ranges_roundtrip` | "AK-A8", recorded on its own branch | not one moved in the merge |
| `ops_json`, `docs/operations.md` | texts | read |

## Gates

On a machine at 5 to 9 times its load, nearest tests only; public CI and the owner's Mac run the rest.

| Gate | Result |
|---|---|
| theta-postflop library (before the last commits, which do not touch it) | 256 passed |
| theta-study library | 119 passed |
| theta-api: golden_api, golden_formats, golden_ranges, no_deal, range_typos, flop_default_weight and its HRC twin, turn_default_weight, postflop_bunching, bunching_default_fixed, bunching_exact_refused, native_saves, merged_pairs, fgs_seating, report_model_storage, report_model_memory, report_bunching_memory, stop_and_resume | pass |
| theta-cli, all; `check-docs.sh` with the `fast-test` build | pass |
| theta-server, every file, the last repairs over three runs (`problems`, `payouts`, `preflop_settings` again after them) | pass |
| theta-pio, theta-play, theta-cards, theta-runtime, theta-save | pass |
| Type check with `gpu-cubecl`, all targets, on 9121d10d0 | pass |
| clippy, the workspace | no warning on a line this merge adds |
| Type check for macOS (aarch64) with `gpu`, all targets, on 82f3c5fca | pass |
| `check-arch.sh --strict`, `check-windows.sh`, `secret-scan.sh`, `path-scan.sh` | pass |
| Every tracked shell script read (`-n`) by a bash 3.2.57 built for it | pass; `bench.sh` and `same-bits.sh` failed before the fix |
| Pages (jsdom and Chromium): home, parity, preflop-advanced, page-settings, postflop, multiway, w3-postflop-form, w5-import, devices, sims-reports | pass |
| Pages: autosizing (stopping a run, 30 s), tourney (a solve, 120 s) | one timed check each did not come in time; the rest of both passes. Not run again |

**Not run here:** theta-preflop's tests, theta-postflop's integration tests, the other theta-api tests (library, ladder, exploit, spill, reports among them), every GPU.

**On the Mac beside the usual script:** the averaging commands of `../averaging_flop_check_2026-12-24` (`flop_default_weight` and `gpu_kernels_use_the_weight` with `gpu`, `averaging_bench flop-default gpu`).

## Known, not changed

- The bar of the `compact_avg` test (`fast.rs`, 0.0055) stays: it lies between the largest average measured, 0.0050, and the smallest last iterate, 0.0059, and the test's rounding is the same on every run.
- Two probes proposed after the third merge are not written: pruning on a reduced against the full tree; a 16-bit last iterate expanded and continued. A symlinked range or model file still becomes a plain file on saving.

- `solve_partial` (a Pio command) still answers ok! for a spot in which nothing can be dealt.
- The page of 2026-12-24 on clear errors says that the app has no 3-way page: true of its branch.
