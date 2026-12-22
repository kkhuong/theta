# Refactor phase 6: the API audit (2026-12-17)

Phase 6's API audit ([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md), "Phase 6 additions"). It covers five things:
- splitting theta-api's `nash.rs`;
- giving the engines' result types result names;
- moving display text out of the engines;
- sorting theta-api's code into operation glue and feature logic, then moving the feature logic out, including the
  postflop session layer;
- adding a check-arch rule that catches feature logic coming back.

It was done on branch `theta-p6-api-audit` (slot e), rebased on main 548b674 (EV / EQ / EQR merged), so the session
layer moved with slot A's fields. The machine is an M3 Pro with 18 GB, shared with other agents (load up to 107, swap
up to 7 GB during the night). Correctness was checked with the `fast-test` profile.

Code moved, not changed. No golden test was re-recorded.

## What moved where

| From | To | Notes |
|---|---|---|
| theta-api `nash.rs` (3,458 lines) | `nash.rs` (542) + `nash/args.rs` (request types and their conversion), `nash/schemas.rs` (the `nash` / `load` schemas), `nash/montecarlo.rs` (the Monte Carlo engine's run, sampling and report), `nash/load.rs` (`load`) | Items private to `nash` became `pub(super)`. |
| theta-postflop `exploit::ExploitView`, `exploit_view`; `solver::why::WhyView` | `ExploitResult`, `exploit_result`; `WhySplit` | Internal names only. No other `*View` type exists in the engines. |
| theta-postflop `exploit::why_kind_label` | theta-study `why::kind_label` | The category names (`MADE_LABELS`, `DRAW_LABELS`) stay in theta-cards. They are the category vocabulary, and `hand_categories` and the reports show them too. |
| theta-postflop `exploit::bet_kind`'s words ("value bet", "semi-bluff", ...) | theta-study `why::bet_label` | `bet_kind` now returns the enum `exploit::BetKind`. |
| theta-postflop `tree::Action::label` ("FOLD", "BET 100") | removed | It had no caller. `Action::token`, the engine's path names, stays. |
| theta-api `nash/plots.rs`, its computation (hot/cold, range vs hands / players / best response; 350 lines) | theta-study `plots` | theta-api keeps the `plots` argument, its schema and the lookup of the decisions and actions it names. |
| theta-api `rangeev.rs` (`filter_by_edge`, `ev_graph`) | theta-study `rangeev` | The arguments and schemas sit beside the work, as in the other study services. |
| theta-api `nash/fgsdepth.rs`, its rules (HRC's FGS depth rules: text, parsing, the depth for a player count) | theta-hrc `fgsdepth` | theta-api keeps the `fgs_depth` operation and `nash`'s `depth_rules` glue. |
| theta-api `nash/args.rs`, the `equity` argument (`EquityArgs`, bounty, MTT, milestone and rake arguments, `into_model`), and its schema from `nash/schemas.rs` | theta-study `equity` | One vocabulary, preflop and postflop. `nash` re-exports `EquityArgs`. The schema JSON is identical. |
| theta-api `cash.rs` | theta-study `cash` | theta-api re-exports it as `theta_api::cash` (theta-cli uses it). The test that runs every preset through `nash` moved to `theta-api/tests/cash_presets.rs`. |
| theta-api `gtow.rs` (`gtow_range`) | theta-study `gtow` | |
| theta-api `postflop_bunching.rs` | theta-study `spots::bunching` | `from_preflop` reads a saved or live Monte Carlo hand, which belong to theta-api's sessions, so it goes through the host's new `preflop_line`. |
| theta-api `control::{building, results, building_done}` | theta-runtime `control` | These only need theta-runtime (`control`, `interrupt`). theta-api's `control.rs` re-exports them. |
| **theta-api `postflop.rs` (heads-up part, 2,500 lines) + `postflop/engine.rs`, `postflop/exploit.rs` (all but the operation list), `postflop/icm.rs`, `postflop/as_model.rs`** | **theta-study `spots` (`spots.rs`, `spots/engine.rs`, `exploit.rs`, `icm.rs`, `as_model.rs`, `bunching.rs`)** | The postflop session layer, the version with slot A's EV / EQ / EQR fields. theta-api's `postflop.rs` (190 lines) lists the operations, dispatches them and wraps their `Output`. It keeps the 3-player mode's JSON (`postflop::multiway`, `postflop_solve_multiway`). |

**theta-study without a host.** A flop report, the turn cards and the reports' villain model now call `spots`
directly; the host trait no longer has a `postflop` method. Three uses of the host remain:
- `host::call` runs other operations through theta-api's solve cache: My Hands (a range fill, the import and review
  of hands, its solves through the cache) and the report queue (reports through the cache).
- The WHY lines of a report now call `spots::exploit` directly. `postflop_why` is not cached, and theta-api's `call`
  added nothing there: no model names in its arguments, and thread budget 0 keeps the caller's.
- `host::preflop_line` serves `bunching.from_preflop`.

**Cargo.** theta-study now depends on theta-pio (layer 2, the UPI interpreter that the sessions use), theta-save
(`.theta` detection) and rayon. It gains a `gpu` feature (`theta-postflop/gpu`), and theta-api's `gpu` turns it on.

**Lines (`src/**/*.rs`).** theta-api went from 24,705 to 19,087; theta-study from 6,490 to 12,115.

## theta-api after the audit: what stayed and why

Operation glue (stays):
- `lib.rs`: the operation list, `call`, dispatch, the small range / icm / eval operations.
- `cache.rs`: the solve cache.
- `control.rs`: jobs, progress JSON.
- `reference.rs`: `docs/operations.md`.
- `study_host.rs`.
- The thin wrappers `play.rs`, `models.rs`, `linestats.rs`, `history.rs`, `convert.rs`, `gui.rs` and `tracker.rs`.
- `postflop.rs`: dispatch to `spots`.
- `postflop/exploit.rs`: the exploit tools' operation list.
- `postflop/multiway.rs`: the 3-player JSON, by phase 2's decision.
- The `nash` operation:
  - `nash.rs`, `args.rs`, `schemas.rs` and `load.rs`;
  - `treeschema.rs`, `selection.rs` and `caps.rs`;
  - `session.rs`, which replays the API's `steps`;
  - `live.rs`, `live/mc.rs` and `live/stop.rs`, the live sessions, which are API sessions;
  - `detail.rs`, whose JSON is the contract;
  - `realize.rs`, the preflop-postflop bridge that ARCHITECTURE puts in the API.

Feature logic still in theta-api, left for later with the reason:

| File | Logic (about) | Target | Why not now |
|---|---|---|---|
| `tune.rs` | Calibration of the speed settings (650 lines) | theta-runtime's tuner or a tool | It runs whole operations through `call_uncached` and `control`. It needs a host trait first, as study's. |
| `nash/montecarlo.rs`, `nash/branch.rs` | Sampling to a target CI, `sample_more`, add branch, subtree runs, MC locks (600 lines) | theta-preflop `mc` | They are woven into `crate::control` hooks (between chunks, live sessions) and `McOptions`. A progress / hook trait in theta-runtime first. |
| `nash/handconfig.rs` | Rules to HRC's `settings.json` (300 lines) | theta-hrc | Clean, but `arguments_of` / `settings_of` are tied to `NashArgs` and the tree schema, and the tests pin the JSON both ways. |
| `viewed.rs`, `nash/saved_line.rs` | A `.hrcv` as an export tree, lines of a viewer save (350 lines) | theta-library | `RangeNodes` (library.rs) and `Selector` must move first. This also unblocks parts of `archive.rs`, `tools.rs` and `bunching.rs`. |
| `library.rs`, `tools.rs` | Range exports (200 lines), the Pio export of a nash tree (100 lines) | theta-library, theta-pio | They need the `viewed` / `live` sources. |
| `nash/files.rs`, `nash/lazy.rs` | HRC's hand-file commands, a lazy save read (400 lines) | theta-hrc / theta-save | They refuse a live hand (`crate::live`) and use `McOptions`. |
| `selfplay.rs`, `bunching.rs` (the HRC dialog), `archive.rs` | Hand-history writing, bunching sampling, bubble texts (400 lines) | theta-study / theta-hrc | They open hands through the API's live sessions. |
| `gui/bubble.rs`, `gui/mttstacks.rs`, `gui/library.rs`, `nash/preview.rs`, `review.rs` | HRC dialog texts, the stack generator's RNG, library organising, preview columns, review text (500 lines) | theta-hrc / theta-library / theta-study | Small, little gain per move. A good follow-up batch. |

The common blocker is `crate::control` (Monte Carlo chunk hooks) and `crate::live` (live sessions). A small hook trait
in theta-runtime, as `theta_study::host` is for the study services, would let the Monte Carlo logic move to
theta-preflop.

## check-arch

Rule 3 (api-solver) gains two checks:
- (d) No theta-api source file over 1,000 lines, except those listed with a reason in `API_LARGE` (now only
  `nash/args.rs`, the request types of `nash`). Operation glue is small, so a big file is feature logic coming back.
- (c) The moved plots and Filter by Edge must not come back under their names.

Counts, report mode:

| | before (main 548b674) | after (this branch) |
|---|---|---|
| deps | 0 | 0 |
| dup | 0 | 0 |
| api-solver | 0 | 0 (the new rule (d) flags `postflop.rs` at 2,568 lines on main; 0 after the move) |
| unsafe | 7 | 7 (slot B's) |
| size | 2 (`theta-pio/src/session.rs`, `theta-api/src/nash.rs`) | 1 (`theta-pio/src/session.rs`, the documented exception in slot B's branch) |
| total | 9 | 8; 0 with slot B's branch |

## Checks

- **Cargo features** (`cargo tree --workspace -e features`): the default build's enabled features are identical for
  every package (`features_default.diff` is empty). With `-F theta-cli/gpu`, the one difference is that theta-study
  now has `gpu` on (`features_gpu.diff`). That is what keeps the session layer's GPU path:
  `#[cfg(feature = "gpu")]` in `spots/engine.rs`. theta-postflop's `gpu` is on in both builds.
- **Spot check.** Release builds of base (main 548b674) and new (this branch), 3 repeats alternating sides, under
  the benchmark lock (taken 02:31, load 2.8). Every answer is identical.

  | case | base median | new median | answers |
  |---|---|---|---|
  | `report` (flop report, 13 flops, theta call): wall / CPU / RSS | 63.09 s / 544.1 s / 1,117.7 MB | 62.67 s / 543.7 s / 1,145.5 MB | fingerprint identical |
  | `play_turn` (Play's exact turn re-solve): wall / RSS | 1.09 s / 64.2 MB | 1.07 s / 64.0 MB | identical |
  | `postflop_solve` through the API (turn, 400 iterations, 8 threads, .theta save): wall / CPU / RSS | 0.41 s / 3.12 s / 131.5 MB | 0.41 s / 3.11 s / 125.2 MB | JSON identical (times, memory and paths masked) |
  | `postflop_load` of that save: wall / RSS | 0.06 s / 113.3 MB | 0.06 s / 113.2 MB | JSON identical |

  `report`'s RSS is flagged by bench.sh's 2 % bar (+2.5 %). The repeats overlap: base 1,117.7 / 1,127.4 / 1,113.5
  MB, new 1,145.5 / 1,153.7 / 1,127.6 MB. Its CPU time is equal. The code moved without change, and the API-level
  solve shows the opposite sign (-4.8 %), so this reads as run-to-run noise of a 1.1 GB, 11-thread process, not a
  cost of the move. A rerun with more repeats would settle it (decision 5).

  Sources: `scripts/bench.sh ab BASE NEW OUT --reps 3 --only report,play_turn` (`spotcheck_ab.txt`) and
  `api_spot.sh` (`spotcheck_api.tsv`). The bench cases `turn` and `save` run pf_perf, an engine example that the move
  does not touch, so the API path was timed with `theta call` instead.
- **Gates** (on 33e5f11 + docs):
  - Full suite under nextest (`--profile fast-test`, 3 test threads): 1,137 run, 1,137 passed, 14 skipped. Doctests
    pass. No golden test changed or was re-recorded.
  - `scripts/slot.sh verify e`: clean.
  - `scripts/check-docs.sh`: every operation and command documented.
  - check-arch: 8 (deps 0, dup 0, api-solver 0, unsafe 7, size 1), all slot B's.
  - theta-check (river_polar, river_srp, turn_srp): all PASS (value differences 0.001 %, 0.070 % and 0.010 % of the pot).
  - `git merge-tree` with `theta-p6-unsafe` (slot B) merges cleanly.
  - An earlier `test-affected` run, at load 72, failed `study_report_queue::one_at_a_time_remove_stop_and_estimate`
    on its 30 s wait ("the queue did not finish"). It passes in the full run. It is a timing test under load, and the
    code it runs did not change.

## Decisions for the owner

1. **Where the session layer went.** It went into theta-study (`spots`), not into a new crate. ARCHITECTURE's layer 3
   has only theta-study and theta-play, and the sessions' users are the study services and theta-api. Play has its
   own exact re-solve and may not use theta-study. If Play or the batch runner ever needs the open-spot sessions, a
   small layer-3 crate under both services (`theta-spots`) would be the next step. Moving it later is a rename.
2. **The host is not gone.** My Hands and the report queue still call operations through theta-api's solve cache
   (`host::call`), and `bunching.from_preflop` reads the API's live Monte Carlo sessions. The flop reports, turn
   cards and villain model run without a host. Making My Hands host-free means moving the solve cache to a service;
   that is a later step.
3. **The equity argument in theta-study.** `nash`'s `equity` argument (type and schema) is now theta-study's, so the
   postflop sessions take it without theta-api. The alternative was theta-preflop, but engines hold no JSON schemas.
4. **check-arch's size rule for theta-api** is 1,000 lines per file, with `nash/args.rs` (1,058) listed. Say if you
   want a lower bar (800 would also flag `tune.rs`, `nash/montecarlo.rs`, `nash/branch.rs`, `nash/handconfig.rs`,
   `nash/live/mc.rs` and `lib.rs`, i.e. the remaining feature logic above) once those are moved.
5. **`report`'s +2.5 % RSS in the spot check.** It is most likely noise, for the reasons above. Say if you want a
   5-repeat rerun of `report` before the merge (about 10 minutes under the lock).
