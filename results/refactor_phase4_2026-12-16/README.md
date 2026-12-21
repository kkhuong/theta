# Refactor phase 4: services and the thin API (2026-12-16)

Phase 4 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md), with phase 3's theta-history split: the study
services and Play out of theta-api, hand histories out of theta-preflop and theta-api, theta-api as the operation
registry, and one resource manager for every in-memory registry. Branch `theta-p4-services` (slot c), rebased on main
33c2c04 (phases 2 and 3 Pio merged). Machine: M3 Pro (5 P + 6 E cores), 18 GB, shared with two other agents (load 10-80, swap
4 GB through the afternoon). Correctness with the `fast-test` profile; timings with `--release`.

## What moved where

| From | To | Notes |
|---|---|---|
| theta-preflop `history` (parsers, model, jregex / jtext / jdate / zones / xml, tracker, writer; 7,848 lines) | crate **theta-history** | layer 2; depends on theta-preflop and theta-runtime. Tests and fixtures (`tests/data/history`) moved with it |
| theta-api `history.rs` (`hand_json`, `summary`, `source`) | theta-history `view` | the `import_hands` / `tracker_import` operations' JSON stays in theta-api (`history.rs`, `tracker.rs`) |
| theta-api `models/vault.rs` (reading VAULT: `default_db`, `query`, `quote`, `position_key`) | theta-history `vault` | the model builder went to theta-study |
| theta-preflop `fgs/review.rs`'s reading of a `Hand` | theta-study `review` (`review_hand`) | the FGS review takes a `ReviewHand` (what it needs of a hand); FGS internals untouched. Review fixtures (`tests/data/review`) moved to theta-study |
| theta-api `postflop_study.rs` (hand categories, node study, quiz, flop reports), `report_summary.rs`, `flopsets.rs`, `best_size.rs`, `turn_cards.rs`, `report_queue.rs`, `myhands.rs` | crate **theta-study** `postflop`, `report_summary`, `flopsets`, `best_size`, `turn_cards`, `report_queue`, `myhands` | their postflop solves run on the API's sessions through `theta_study::host` (installed by theta-api) |
| theta-api `linestats.rs` (sampling, sessions, the panel's text) | theta-study `linestats` | theta-api opens the hand (saved or live) and calls `begin` / `sample` |
| theta-api `models/` (profiles, presets, corrections, VAULT builder, models on preflop seats) | theta-study `models` | `preflop_trust` (drives the nash operation's solver) and the schemas stay in theta-api `models.rs` |
| theta-api `postflop/model.rs` (play-as-model fitting and locking) | theta-study `models::postflop` (`lock_model`, `unlock_model`, `fit`) | the operation on an open spot is theta-api `postflop/as_model.rs` |
| theta-api `play/` (rules, sessions, bot, blueprint, flop / exact re-solves, tournaments, hand log) | crate **theta-play** | builds and tests without theta-api; the `play_*` schemas are theta-api `play.rs` |
| theta-api `play/review.rs` (decision grading) | theta-preflop `grade` | below both services (theta-study's My Hands and theta-play use it; they may not use each other) |
| theta-api `control` (Control, current, under) | theta-runtime `control` | theta-api re-exports it; the jobs and the preflop build hooks stay |
| theta-api `nash::seat_names` | theta-study `models::preflop::seat_names` | re-exported by `nash` |
| tests that need the API | theta-api `tests/models_ops.rs`, `study_postflop.rs`, `study_turn_cards.rs`, `study_report_queue.rs`, `play_api.rs` | the pure ones stay unit tests of the service crates |

Source lines (`src/**/*.rs`): theta-api 35,142 → 24,556; theta-preflop 29,951 → 22,204; new: theta-history 8,046,
theta-study 6,439, theta-play 3,897; theta-runtime 1,533 → 2,204 (control, registry, cache migration).

theta-library (HRC's library files) is theta-study's library part by the architecture's map; it stays its own crate
for now (merging it is churn with no gain; check-arch maps it to theta-study).

## The resource manager

`theta_runtime::registry` (README of theta-runtime): a `Registry` keeps, per entry, when it was last used and the
bytes it holds, with limits `max_entries` (LRU), `max_bytes` (drop, or for a spilling registry name entries to move to
disk) and `idle` (expiry); an entry in use is never dropped. Limits come from `THETA_<NAME>`, the tuning file's
`limits` object, or a default (memory budgets: a share of the machine's memory). `report()` lists every registry.

| Registry | Before | Now |
|---|---|---|
| open postflop spots (`postflop.spots`) | kept until `postflop_close`, files opened by name too | budget `THETA_OPEN_SOLVES_MB` (a quarter of the memory, at least 1 GB): idle spots over it are written to `spill/<pid>/<handle>.theta` in the cache directory (f32, exact) and read back on use; spots that cannot go through a `.theta` (Pio's algorithms, `.cfr` without settings, GPU, trust, `upi`) stay |
| play-as-model chips (`postflop.models`) | never removed on `postflop_close all` | go with their spot |
| flop-report cache (`study.reports`) | unbounded | 64 reports / 256 MB of JSON, LRU |
| line-stats sessions (`study.line_stats`) | removed when the sampling ends (already) | the same, listed |
| Play: per-session locks (`play.locks`) | never removed | idle 600 s, never one that is held |
| Play: blueprints (`play.blueprints`) | unbounded | 8, LRU (dropped ones are read back from their file) |
| Play: solves, equity matrices (`play.solves`, `play.equity`) | 6 and 4 (FIFO) | the same, listed |
| background jobs (`api.jobs`) | never removed unless `forget` | a finished job not asked about for 3,600 s expires |
| live preflop sessions (`nash.live`) | own limits (sessions, idle, bytes) | the same limits, listed by the manager |

A test checks that a spilled spot comes back with the same node answers and solves on (`theta-api/tests/spill.rs`).

## Gates

| Gate | Result |
|---|---|
| Full suite | `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast --test-threads 3` on main 33c2c04 + this branch: **1,124 passed, 0 failed, 14 skipped** (133 binaries) ([nextest.log](nextest.log)); doctests (`cargo test --profile fast-test --doc --workspace`): 15 binaries, 0 failed (1 ignored) |
| Goldens | golden_api, golden_cli, golden_formats, golden_ranges, theta-pio `golden`: pass. Re-recorded only for the owner's approved text change (below) |
| theta-play without theta-api | `cargo tree -p theta-play` has no theta-api (dependencies: theta-preflop, theta-postflop, theta-runtime); its tests (`tests/play.rs`) and example `pf_perf_play` build and run without the API |
| theta-check | river_polar, river_srp, turn_srp PASS (value diff 0.001 / 0.070 / 0.010 % pot, as in phases 1-3) ([theta_check.log](theta_check.log)) |
| check-docs | `scripts/check-docs.sh`: docs cover every operation and command |
| slot verify | `scripts/slot.sh verify c`: the test binaries name only this checkout |
| check-arch | 18 -> 10 against main (deps 5 -> 1, api-solver 4 -> 0; dup 0, unsafe 7, size 2 unchanged); nothing new ([before](arch_violations_before.txt), [after](arch_violations.txt)) |
| Soak | memory returns: below (32 MB budget) |
| A/B | answers identical, footprint within 2 %, CPU time equal: below |

check-arch, by group: deps 5 -> 1 (gone: "theta-preflop mixes layers", "target crate theta-history / theta-study /
theta-play does not exist yet"; left: theta-hrc, a later step); api-solver 4 -> 0 (gone: models/corrections.rs,
models/preflop.rs, play/exact.rs, postflop/model.rs; the check now also fails if the moved algorithms' defining
functions come back into theta-api: `fn fit(`, `fn tilt(`, `lock_player_with`, `struct ExactGame`).

## Soak

`scripts/soak.sh` (300 rounds, THETA_THREADS=4, no ante; postflop solves never closed, a Play hand and a line_stats
sampling every 5th round, a VAULT model and a flop report every 10th). The test changed in this phase, so the old
code was measured with the same test (main 2081175 with this soak file, `soak_main` in the runner) in the same window,
alternating, under the benchmark lock, two runs each ([soak/](soak/)):

- the open solves run under `THETA_OPEN_SOLVES_MB=32` (`SOAK_OPEN_SOLVES_MB`), so that idle solves really spill (at
  the old default 256 none did: 300 solves hold 127 MB by the engine's count);
- besides RSS, every reading at the reference (round 50), round 300 and after `postflop_close all` is also taken as
  **held**: the process's physical footprint after `malloc_zone_pressure_relief` (macOS). RSS keeps the pages the
  system allocator freed but did not return (the test binary uses the system allocator, the programs mimalloc), so
  it swings by tens of MB between identical runs; the footprint does not count them. (A first version read RSS
  after the relief: it equalled raw RSS, kept in [soak_rss_9cc14e7/](soak_rss_9cc14e7/).)

| run | reference held / RSS | round 300 held / RSS | after closing held / RSS | after closing vs reference, held / RSS | spilled |
|---|---|---|---|---|---|
| main 1 (old code) | 458.3 / 485.5 | 706.5 / 733.6 | 513.9 / 569.5 | **+55.6** / +83.9 | - |
| main 2 | 487.4 / 514.7 | 729.8 / 757.0 | 516.5 / 567.6 | **+29.2** / +52.8 | - |
| phase 4, budget 32 MB, 1 | 458.5 / 485.8 | 450.6 / 502.1 | 451.3 / 502.8 | **-7.2** / +17.0 | 208 |
| phase 4, budget 32 MB, 2 | 484.5 / 512.2 | 455.5 / 508.1 | 456.2 / 508.8 | **-28.4** / -3.3 | 208 |
| phase 4, no budget, 1 | 466.4 / 493.9 | 635.1 / 665.2 | 496.7 / 567.0 | **+30.3** / +73.1 | 0 |
| phase 4, no budget, 2 | 465.0 / 492.0 | 590.0 / 630.9 | 432.8 / 566.7 | **-32.2** / +74.7 | 0 |

Under the budget memory stays flat through the run (round 300 at or below the reference, against +242-248 MB for the
old code) and returns below the reference after closing, in both runs: **`SOAK_MAX_GROWTH_MB=0` holds** (the gate,
on held memory). With no budget (every solve kept, as before) the new code ends at -32 / +30 MB held, the old code
at +29 / +56: not worse.

**The no-budget +127 MB of the first runs** ([soak_first_256mb/](soak_first_256mb/), `nospill`: RSS +127.1 MB after
closing, against phase 0's +52.1 MB) was a raw-RSS reading, one run, in a window with load 10-26: the same code
measured twice the same way gives +73 and +75 MB RSS, the old code +84 and +53 MB RSS, and the held readings
(-32 / +30 against +29 / +56) show that nothing stays that the old code freed. What remains above the reference in
RSS is pages the system allocator keeps. The registries after the runs hold the same as before or less: Play's
per-session locks (about 55, a few bytes each, expire after 600 s idle), one blueprint, 6 Play solves and 4 equity
matrices (bounded before too), 30 finished reports (130 KB of JSON, now LRU-bounded), no models, no jobs.

The product default of the open solves' budget is not 32 MB: `THETA_OPEN_SOLVES_MB`, else the tuning file's
`limits.open_solves_mb`, else a quarter of the machine's memory, at least 1 GB (`registry::memory_share_mb(0.25,
1024)`; 4.5 GB on this Mac). The soak sets 32 MB through its own environment only.

## A/B against main (API-level cases)

`scripts/bench.sh run` of main 9cc14e7 and this branch rebased on it (release, `THETA_CACHE=off THETA_TUNE=off`,
postflop cases no ante, Play `play100` with the live 1bb BB ante from the stack), alternating old, new, old, new,
3 repeats each, under the benchmark lock, 21:00-21:40, load 6-25 ([ab/](ab/)). Medians of the 6 processes of each
build ([ab/pooled.md](ab/pooled.md), CPU time [ab/cpu.md](ab/cpu.md)):

| case | main wall s | phase 4 wall s | wall | main CPU s | phase 4 CPU s | CPU | footprint | answers |
|---|---|---|---|---|---|---|---|---|
| report | 69.93 | 71.38 | +2.1 % | 551.9 | 550.7 | -0.2 % | -0.7 % | same |
| play_turn | 1.215 | 1.880 | +54.7 % | 11.05 | 11.01 | -0.3 % | +0.4 % | same |
| play_river | 0.040 | 0.040 | 0 | 0.030 | 0.035 | one tick | -1.8 % | same |
| play100 | 0.100 | 0.095 | -5.0 % | 0.090 | 0.090 | 0 | 0.0 % | same |
| conc_turn4 | 1.388 | 1.543 | +11.2 % | 10.39 | 10.30 | -0.9 % | +0.1 % | same |
| save | 0.310 | 0.400 | +29.0 % | 2.42 | 2.42 | +0.2 % | -0.3 % | same |
| turn | 0.325 | 0.330 | +1.5 % | 2.94 | 3.05 | +3.7 % | +0.5 % | same |

The wall-time jumps are the last round's load (new_2 ended at load 25): in round 1 the new build was faster on every
one of these cases (play_turn 1.14-1.45 s against 1.21-1.62 s, save 0.27-0.29 against 0.30-0.32, conc_turn4 1.29-1.36
against 1.37-1.41), and its CPU time is the same as the old one's in both rounds. `turn` is theta-postflop alone
(code this phase does not touch): its +3.7 % CPU is the noise of the window. No regression; every answer the same.
An earlier A/B (16:17-19:44) ran at load 15-42 and was cut into by another agent's runner (it called this phase's
runner, which had a shared name); it was deleted.

## Golden re-records

Only for the text change the owner approved (no answer changed): golden_api `tune` (`threads.realize`'s "what"
without "(theta-realize)"), golden_cli `ops_list` and `ops_json` (range's `ranking` without "theta_core::hands", the
cash-game caps and `postflop_icm` without "theta-core", `postflop_solve_multiway`'s description and schema pointing
to docs/reference/multiway.md, the realization `cache_dir` default), docs/operations.md regenerated. A golden case fix,
not a re-record: `gui_misc_args` pins `tracker_import`'s clock (`now`), whose SQL date bound followed the wall clock
and failed after midnight UTC (also cherry-picked to main).

## Also in this phase (the owner's OK)

- **Realization's table cache** moved from `~/.cache/theta/realize` (on every system) to `realize` in theta's cache
  directory (`theta_runtime::cache::realize_dir`); the old folder's files move there once, on first use (a file
  already there stays; the emptied folder is removed). Tests: `theta-runtime` `migrate_moves_files_once_and_keeps_newer`,
  `subdir_migrates_its_legacy_folder`. USAGE §8, theta-preflop README.
- **Stale crate names** in operation texts and the tuning text (above), and the 3-player save's `writer` field and
  an error message ("theta multiway", not the old crate).

## Decisions for the owner

1. **theta-study's host.** The flop report, turn cards and My Hands solve on the API's postflop sessions through
   `theta_study::host` (theta-api installs itself), because those sessions (open spots, spill, `upi`) are the API's.
   theta-study builds without theta-api, but a program without theta-api must provide a host to run reports. Moving
   the postflop session layer (theta-api `postflop.rs` + `postflop/engine.rs`, about 3,000 lines) into a service
   would make theta-study usable alone; worth it when the batch runner or the website needs reports.
2. **Resource limits in `theta tune`.** The limits come from the tuning file's `limits` object (and the
   environment), but `theta tune` neither lists nor writes them: listing them would change the `tune` output (a
   golden). Say if `theta tune` should show them.
3. **theta-library into theta-study.** The architecture puts the range library in theta-study; theta-library stays
   its own crate (merging is churn; check-arch maps it to theta-study). Say if it should be merged.
4. **Schemas beside the work.** Where a service defines an operation's argument type (line stats, the reports, My
   Hands, models), its schema stayed beside it in the service; Play's (untyped arguments) moved to theta-api. The
   alternative is every schema in theta-api, away from the type it describes.
