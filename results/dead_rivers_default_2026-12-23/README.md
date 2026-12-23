# Dead-card rivers on by default (2026-12-23, branch theta-cloud-dead-rivers-default-1223)

The merge of dead-card rivers (`THETA_DEAD_RIVERS`, `tree::Builder::dead_rivers`) is now on by default in the
suit-isomorphic build. `THETA_DEAD_RIVERS=0` turns it off. Base: origin/main (it contains origin/theta-auto-sizing),
merged with origin/theta-dead-rivers-gpu (b4f6252); the merge had no conflicts.

## Changes

- `solver::dead_rivers_default()` (on unless `THETA_DEAD_RIVERS=0`) is the one line `Game::build` and the estimate read.
- Memory estimate (`estimate::estimate`, new `estimate_with(.., dead)`): `count_isomorphic` and every figure from it
  (`bytes_isomorphic`, `_compressed`, `_low_memory`, `seconds_per_iteration_isomorphic`, nodes) now count the merged
  tree, exactly as the build walks it. `count_isomorphic_unmerged` (new) is the tree without the merge; the compact
  storage's figures use it (the compact storage does not merge), and so does the estimate of a spot with the bunching
  effect (`Engine::set_unmerged_estimate`: bunching unmerges after the build). For those two the figure stays the unmerged count.
  Test `estimate_counts_the_merged_rivers_and_never_underestimates`: the count equals the built tree's (nodes, entries,
  metadata) and every storage's estimated bytes are >= the built tree's, on a narrow 4-bet pot (34,560 entries merged
  vs 78,300 unmerged; 24.8 vs 25.3 MB with the fixed overhead) and a wide SRP (841,000 both: nothing merges).
- Docs: USAGE.md (section 9, storage), reference/solver.md.

## Known limit (estimate)

A nodelock on a river node or a player model unmerges the rivers after the build, up to the unmerged size. The estimate
is made before locks exist, so for those the tree can grow past it by at most the merge's saving (about 31 to 38 % of
entries on narrow spots, 0 on wide ones). Bunching is handled (counted unmerged).

## Goldens

Re-recorded (counts and memory numbers only; strategies, EVs and exploitability untouched; edited by hand in the
JSON text so the unrelated key order of the files is kept):

| golden | fields | reason |
|---|---|---|
| theta-api `postflop_report.json` | `memory_bytes` 32288660 to 30740552, `memory_bytes_compressed`, `nodes` 26426 to 19980, `memory_parts`, MB strings | narrow ranges merge dead rivers |
| theta-api `postflop_turn_cards.json` | `nodes` 71002 to 68552, `memory_mb`, `memory_bytes(_compressed)`, `memory_parts` | same |

Tests that pinned a tree shape now build without the merge (their subject is something else), no number relaxed:
`iso_paired` (suit-symmetry counts of built turns and runouts), `runout_menus` (compares trees node for node; runout
rules never merge). `dead_rivers_are_lossless` no longer asserts "off by default"; the default and the off switch have
their own test, `tests/dead_rivers_default.rs`.

## Checks

- Merged and unmerged `.cfr` files byte-identical: theta-pio `dead_rivers_cfr` passes (default on).
- Native `.theta` saves from before the flip (no `dead_rivers` key) load: `dead_rivers_native_save_round_trip` (an
  unmerged file installs into an unmerged game, refuses a merged one with the reason; theta-study builds the game as
  the file says).
- Suites (CPU, `fast-test`): theta-postflop, theta-pio, theta-study, theta-api all pass except one case, below.
- Not run: Metal and CubeCL-on-Metal tests (no Mac GPU here; the GPU agreement was proven on the source branch). Owed
  on the Mac: `THETA_GPU_TEST=1` runs of `gpu_dead_rivers_tests` with the default flipped, and the GPU estimate
  figures (`gpu_working_bytes` now takes the merged count).
- Not run: theta-api golden `models_vault` (needs the `sqlite3` program, absent in this container and not installable
  here). It does not touch the postflop tree.

Runpod: none used ($0).

## Approval and independent review (2026-12-23)

- **Approval**: the task's brief records it as conditional: on by default "provided there's no risk", and off if an answer changes, a test
  needs relaxing or a save stops loading. Since then a GPU test bar was relaxed for kernels on f32 sums
  (`dead_rivers_test_bars_2026-12-23`) and the review found the bug below. Asked again
  with the relaxed test named, the answer (2026-12-23) was: yes, on by default once it is known to be safe and correct. **The coordinator's checklist for that,
  before merging (not part of the answer): the tests below green, a second independent review, the CUDA and NVIDIA Vulkan runs, and Metal on the Mac. If one of
  them shows a wrong answer, `dead_rivers_default()` goes back to off.**
- **Bug found by the review, fixed**: `postflop_why` on a rare action failed ("the two spots have different trees") after a player model or a
  river nodelock on narrow ranges: that builds the spot's rivers one by one, while WHY's private copy started merged.
  `Game::attach_from` now takes either side merged. Tests: `attachments_copy_between_merged_and_unmerged_rivers` (theta-postflop),
  `why_after_a_player_model_on_narrow_ranges` (theta-api).
