# Merges of 2026-12-24, the fifth and the sixth

Two stacked merges, E and F, on the fourth (58f7d703f). Linux x86-64, 4 cores shared with other work, `fast-test` profile. CPU only.

## What merged, in order

| Merge | Branch | Commit | What it brings |
|---|---|---|---|
| E | `theta-tda-reopen-review2` | 5cc5a18ae | the review of the TDA re-open rule: files of the old rule, a played hand |
| E | `theta-windows-kinds` | 4dea4cd6e | one way to replace a file, names Windows accepts, `check-windows.sh` (check-arch group 10), Windows tests in CI |
| E | `theta-reference-fuzz` | 0188f4fd0 | a slow reference solver and random spots held against it, 2-way and 3-way; the bugs it found fixed |
| E | `theta-2way-bunching-twins` | 50cefeb6f | texts of the suit-twin fix |
| E | `theta-report-model-fit` | a34214f05 | reports against a player model that do not fit in f32 keep an average (`compact_avg`); every storage counts the model's nodelocks |
| E | `theta/CLAUDE.md` | bb7b2ee3a | four commits of working rules |
| F | `theta-bunching-default-everywhere` | fda2f7072 | **bunching on by default wherever the folds are known**, reports included; exact by itself on narrow rivers and turns, a warning on flops (decided by the owner) |
| F | `theta-app-parity` | 29f34eafa | the new app: every operation and argument of the API; a save opened in HRC mode keeps its bunching (6e2658696) |

## Faults that only the merged tree had

| Features | Fault | Fix, test |
|---|---|---|
| bunching by default, dead-card rivers | every such solve built the merged tree, then a second one without the merge, both in memory at once; bunching turned off was counted unmerged | `spots/setup.rs`; `bunching_builds_the_rivers_out_at_once_and_off_keeps_them_merged` |
| bunching by default, memory plans | neither the weights (up to 13 MB a flop with marginal, 2 GB with exact) nor the folded players' tables were in the plan: a river under a limit of 200 MB took 722 MB. The time was the same for every method, and an estimate said marginal where exact would run | the method is settled first (`bunching::settle`), its cost counted (`bunching::cost`), one large table kept at a time; `theta-api/tests/report_bunching_memory.rs` holds the peak of solves (three methods, turn and river) and of reports to the plan |
| payoffs counted from losing the pot, the reference solver | with bunching the reference counted whole equities: heads-up seed 339 differed by 1 % in a regret. Not a fault of the engine | the reference works out its own zero; the bars are as they were |
| `cfr_variant` "auto" (t^4 on turns), automatic storage for model reports | the name "auto" was refused as a variant | `spots.rs`; `the_automatic_variant_goes_with_every_storage` |
| 16-bit rows without sums, the last iterate on a GPU | a panic in the copy back | `subtree_plan.rs`, refused with its reason; `a_16_bit_last_iterate_is_refused` (needs a GPU) |
| 16-bit rows without sums, a viewing save | read sums that are not there | `save.rs`; the strategy16 save test in 16 bits |
| TDA re-open rule, the 3-way reference | the reference had the old rule | `reference/tree3.rs` |
| the Windows check, the new app's tests | a Unix path in a test | its reason beside it |

Found by the independent reader of bunching by default, and fixed in F:

- With folded ranges typed by hand a flop warns from a share of 0.2 % (`NARROW_SHARE_TYPED_FLOP`), not 0.5 %; the charts' and a line's folds stay at 0.5 %.
- A method named beside `seats` stays: `marginal` was still turned into exact.
- Where exact was refused, the save of the marginal answer was opened as exact (EV 67.8 for 78.3). A save is opened, and solved again, with the method it was solved with; such an answer is not kept in the solve cache;
  `run.bunching.why_not_exact` says why. `theta-api/tests/bunching_exact_refused.rs`.
- Hands that can never be dealt together (AK against KQ on a king with KK folded) are refused with every method; best size and patterns name the flops they are unsure of, as reports do; the warning is in plainer words.
- WHY explains a rare action on a private copy of the spot; the copy took exact by itself where the spot had kept marginal (AcKc -32.7 for -75.7). It keeps the spot's method (`bunching_exact_refused.rs`). The other places that solve again
  (saves, spills, re-solves, reports, best size, patterns, packs) take the caller's settings or go on in the same game (read).
- The time estimate has the seconds of counting the folded cards; Fast mode picks its tree with the time of the method that will run. Under a tight limit marginal counts sampled deals, and a save says so.
- In HRC mode narrow folds are warned of and exact is never taken by itself (tested). In HRC mode arguments resolved twice lost the bunching; tests for a solve and a report, and `resolving_twice_changes_nothing` over 88 spots and four operations.

## Two features, each right alone

| Pair | Checked by |
|---|---|
| default bunching, t^4, suit twins on a reduced tree, nodelocks, ICM, saves, head starts | `bunching_default_fixed.rs`, `a_default_turn_with_the_seats_folds`, against t^2 and the tree written out |
| default bunching, payoffs from losing the pot | every way in (`set_icm`, `set_utility`, terminal values, `restore_bunching`) calls `count_payoffs_from_losing`; readers add the zero back (`node_values.rs`); `bunching_marginal.rs`, the reference |
| default bunching, model reports, both storages | `report_bunching_memory.rs` |
| WHY, payoffs from losing the pot | WHY shows gains only, the zero cancels (read) |
| 3-way, default bunching | no dead-card rivers there and the weights go on in place: one tree (read). The 3-way estimate does not count the weights (at most 20 MB) |
| predictive variants, dead-card rivers, saves | `averaging_pairs.rs`, `a_predictive_save_with_dead_rivers_goes_on` |
| pruning, t^4, dead-card rivers, nodelocks | `averaging_pairs.rs`, `pruning_under_t4_with_dead_rivers_and_a_nodelock` |
| `compact_avg`, dead-card rivers | `a_solve_that_a_model_builds_out_is_counted_built_out` |
| the name check, player models; the time-stamped folder of a ladder | `a_name_that_cannot_be_a_file_says_why`, `two_ladders_in_one_second_have_a_folder_each` |

## Conflicts worth a look

- `theta-app-parity` has the averaging choice in Advanced (`postflopsettings.js`), the third merge had a select of its own: the Advanced one stays, with t^2, t^3, t^4 first in its list; the badge and the "Averaging" row stay.
- `warm.rs`: a head start is allowed between games with the same marginal weights and under any averaging weight.
- `spots/spots.rs`: the count of `compact` is the unmerged one; `model_lock_bytes` and a solve count the same tree.
- `gen/schemas/linux-schema.json` was dropped: nothing reads it.
- `solver.rs`: the predictions' accessors moved to `variants.rs` (3,000 lines).

`theta-bunching-default-everywhere` merged main itself (c821c4357) and met the same files. This tree keeps its own resolutions. Both faults its author fixed there were already right here (bunching that is off for a reason
counted as on; two controls for averaging); their two tests are here. Where the two differ: here the tree is also built without dead-card rivers at once, not only counted so; the averaging list has the
powers of t first and says which run on the GPU.

## Goldens

| Golden | Why | Checked |
|---|---|---|
| E: `gui_misc_args` | a solve with `max_iterations` 0 names its storage and estimate | was null |
| E, F: `ops_json`, `docs/operations.md` | the storage text (`compact_avg`), the seats and the bunching schema, dcfr-g3 and dcfr-g4 on the GPU | read |
| F: `postflop_save_load`, `postflop_solve_node`, `study_modes` | the line that says which bunching was used, on top of the third merge's t^4 numbers | nothing else in them moved |
| F: `postflop_report` | best size's `narrow_fold_flops` | nothing else moved |
| F: those the bunching branch recorded itself (reports, My Hands, WHY) | the bunching line | its own commits say why; not one of them moved in the merge |

No solved number moved through the merges themselves.

## Gates

Nearest tests only; the full suite is public CI's and the owner's Mac's.

| Gate | Result |
|---|---|
| E: averaging_pairs, fuzz_findings, theta-study `spots::`, golden_cli, golden_api, merged_pairs, report_model_storage, stop_and_resume, the quick random search with the reference | pass |
| F: theta-study (117) and theta-cards libraries | pass |
| F: theta-api: golden_api, bunching (five files), native_saves, merged_pairs, report_model_memory, report_model_storage, report_bunching_memory, stop_and_resume | pass |
| F: theta-postflop: the library's reference (400 random heads-up spots, edge cases, 3-way), bunching, storage and symmetry tests; averaging_pairs, bunching_3way, _baseline_2way, _marginal, _node_evs, dead_rivers, fuzz_findings, multiway_tda_raises, suit_twins_2way, warm_resolve | pass |
| F: 300 more random spots against the reference (seeds 910000 to 910300) | no mismatch |
| F: theta-server, every test | pass |
| `bunching_marginal` with half of the fix for payoffs taken out (the count from losing the pot; the zero added back at a node) | fails, as it should; until this merge it did not see the second half |
| Type check with `gpu-cubecl`, all targets | pass, after one repair: `gpu_cubecl.rs` read a flag that only one side defined |
| `pre-ci.sh` with clippy, `check-arch.sh --strict`, `check-windows.sh`, `check-docs.sh` | pass; warnings on rustfmt only |

**The app's pages** (`APP_SMOKE_PAGES=all scripts/app-smoke.sh`, jsdom and Chromium, on a machine at 4 to 8 times its load, so a page's time limit is often what fails): the server's own checks pass; 9 of the 43 pages failed in the one whole run.
Page by page afterwards: `multiway`, `w7-stale` and `autosizing` pass with longer waits, `preflop` 11 of 12 (its last check waits 60 s for a solve of about 110 s here). Open:

- `report-advanced` (7 of 8) and `hands` (0 of 5) ran into their limits of 60 and 300 s; not run with longer ones.
- `devices` fails in the same way with the app branch's own files: on a phone the tournament form's "Advanced" line is 43 px high for 44, and some of its texts overlap.
- `w5-import` (20 of 21) looks for the payouts beside the hand it hands over; they are in its `nash.equity`, which is all the form reads (`importer.js`). The page's check is out of date; nothing here changed `importer.js`.

**Not run here:** Metal, CUDA, Vulkan, arm64, macOS, Windows, theta-check, timings.

**Owed on a GPU:** `scripts/gpu-cloud/bunching_gpu.sh` (marginal bunching on trees with nodelocks and t^4, 2-way in every storage and 3-way), `turn_default_weight`, `a_16_bit_last_iterate_is_refused`, theta-api's `gpu` and `report_model_device`,
the reference's GPU tests; on Metal the same with `--features gpu`.

**WARP** (Windows' software DirectX 12 adapter): bunching is refused there, exact and marginal; the CPU solves it, `gpu_only` is an error. On public CI the marginal test did not come back on the smallest river in 24 minutes. Every other adapter
is tested as before (software Vulkan here: both bunching suites and the router, passed). 3-way solves were refused there already: WARP fails the double-float probe.

## Not done

- The app opens a file that names `marginal` as "On (fast)", which leaves narrow turns and rivers to the program: solving again there may take exact.
- Auto sizes solves each candidate tree for itself: near the memory limit one could be solved with exact and another with marginal, and their EVs compared.
- The 3-way estimate does not count the bunching weights (at most 20 MB).

## Commits nobody but their author has read

The resolutions of both merges and the commits of F after its merges: the method settled before the estimate, the memory and time counts, the refusals, the 0.2 % limit, the tests above; in E the reference's own zero, the `auto` variant and the refusal
of a 16-bit last iterate on GPUs.
