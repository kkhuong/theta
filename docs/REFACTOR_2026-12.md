# The one-time architecture refactor (December 2026)

Goal: reach [ARCHITECTURE.md](ARCHITECTURE.md) in one planned pass, with nothing users or agents see changing
(CLI, API operations and JSON, UPI output, file formats) and no loss of speed. After it, new features build on the
target shape and `scripts/check-arch.sh` keeps it that way.

## What is wrong today (2026-12-15 audit)

- **Duplicated foundations.** Card types and `parse_card` in theta-core, theta-postflop and theta-multiway;
  `parse_board` in theta-postflop, theta-multiway and theta-upi; `Range` in three crates; three evaluators; suit
  symmetry in theta-core (`abstraction/iso.rs`) and theta-postflop (`iso.rs`); card removal in theta-core
  (`mc/bunching.rs`), theta-postflop and theta-multiway; payoff code twice. `docs/MERGE.md` step 2 ("one set of
  primitives") was never done.
- **Two postflop engines.** theta-multiway (6,500 lines) has its own tree, solver, showdown and saves; it gets
  none of the heads-up engine's speed work or fixes (the 2026-12-15 showdown precision fix, the arena).
- **Pio's layout inside the engine.** About 15,000 of theta-postflop's 27,900 lines are Pio tree walks and Pio
  storage fields (v4, v4_large, packed, original_pio, pio_cfr); theta-upi (26,400) reads engine internals directly.
- **Algorithms in the API.** theta-api (39,900 lines) holds Play's preflop matrix DCFR, the live Monte Carlo
  preflop, exploit / trust / why maths, model fitting, rare-line marking and memory estimates. They cannot be used
  without the API (batch runner, website, other tools).
- **theta-core mixes layers.** Foundations, preflop engine, ICM, tuning and hand-history parsing in one crate.
- **Four GUIs.** The app (6,400 lines of JS), Classic (16,100), Studio (3,700), Lab (2,200) and a first postflop
  page.
- **Unbounded in-memory registries in the API.** Open postflop solves (`postflop.rs` `spots()`, GBs each, kept
  until closed; files opened by name too), the flop-report cache (`postflop_study.rs`), line-stats sessions, Play's
  preflop blueprints and per-session locks, the model registry and finished jobs never shrink. A long-running
  server or GUI grows until it swaps. (The disk solve cache already evicts.)
- **Very large files.** `theta-upi/src/session.rs` 26,000+ lines, `theta-postflop/src/solver.rs` 12,000+,
  `theta-api/src/nash.rs` 3,500.

## Phases

Each phase: its own worktree and branch, small commits, the gates below, then merge, full suite, push, and a
report to the owner. Phases run in order because they move the same files; only the GUI phase runs alongside.

| Phase | Work | Gate beyond the standard ones |
|---|---|---|
| **0 Safety net** (after the arena, stage 1, merges) | Golden tests for every API operation, the CLI, UPI scripts and file formats, recorded on the current code. Benchmark suite in one script with a stored baseline. `check-arch.sh` in report-only mode: today's violations become the refactor's checklist | Goldens pass on the unchanged code; baseline recorded; a soak test (hundreds of solves, reports, Play hands and model builds through the API in one process) records today's memory growth |
| **1 Foundations** | Create `theta-cards`, `theta-payout`, `theta-runtime`. Move one implementation of each concept in (the fastest correct one), switch every crate to it, delete the copies | Exhaustive evaluator equivalence: all 133,784,560 7-card hands rank the same as each old evaluator; range parsing round-trips both syntaxes; ICM bit-identical |
| **2 Engines** | `theta-postflop` gains 3-player mode on the arena and the fast kernels; theta-multiway's tests and results move over, then theta-multiway is removed. theta-core becomes `theta-preflop` (foundations moved out; theta-realize merged in). Solver code in theta-api moves into the engines. Tree node metadata moves into arenas too. The preflop equity tables are memory-mapped from a file and shared between processes | 3-way results match today's theta-multiway within its tolerance and run faster; preflop bit-identical; postflop agreement tests and theta-check pass |
| **3 Compatibility** | `theta-pio`: theta-upi plus the Pio walks and Pio fields taken out of the engine (group by group, through the arena's translation boundary). `theta-hrc` and `theta-history` split out | UPI golden output byte-identical; `.cfr` and `.hrcz` round trips identical; engine node types contain no Pio fields |
| **4 Services and thin API** | `theta-study` and `theta-play` created from theta-api's feature code; theta-api reduced to the operation registry. One resource manager (`theta-runtime`) owns every in-memory registry: open solves under a tuner-set memory budget (idle solves spill to a `.theta` file and reload on use), LRU limits on caches and blueprints, expiry for idle sessions, locks and finished jobs | Every API golden identical; `theta-play` builds without `theta-api`; the soak test's memory returns to its starting level |
| **5 GUI** (alongside 2–4) | Inventory Classic / Studio / Lab features missing from the app, port them, remove the older views and their server routes | Every API call the GUI makes is covered by a golden; a scripted smoke run of every page |
| **6 Lock-in** | `check-arch.sh` switched to failing and added to the test run; ARCHITECTURE / MERGE / CLAUDE / agents docs updated; split files above 3,000 lines where it is natural; Miri on `unsafe` modules; benchmark comparison against phase 0; portability check (`cargo check` for x86_64 Linux and Windows) | Zero arch violations; benchmarks equal or better; full suite green |

Standard gates (every phase): full `cargo test --release --workspace`, `scripts/check-docs.sh`, theta-check
(river_polar, river_srp, turn_srp), golden tests, before/after benchmarks for any engine change.

The tools every phase uses (phase 0 made them; [agents.md](agents.md), "Golden tests and the refactor safety
net"):

- **Goldens** (in the normal suite): `golden_api` (theta-api; every operation of `theta ops`), `golden_cli`
  (theta-cli), `golden_formats` (theta-api; `.cfr`, `.hrcz`, model and library files), theta-upi's `golden`.
  They must pass unchanged; `GOLDEN_UPDATE=1` re-records only for a deliberate external change the owner agreed to.
- **Benchmarks:** `scripts/bench.sh run BIN_DIR OUT_DIR`, then
  `scripts/bench.sh compare results/refactor_baseline_2026-12-16 OUT_DIR` (flags > 3 % time, > 2 % memory,
  any changed fingerprint).
- **Architecture:** `scripts/check-arch.sh` (`--strict` in integrate.sh, test-affected.sh and CI since phase 6). Its phase-0 output is the
  refactor's checklist: `results/refactor_baseline_2026-12-16/arch_violations.txt`.
- **Memory:** `scripts/soak.sh OUT_DIR` (phase 4: `SOAK_MAX_GROWTH_MB` must hold).

## Phase 6 additions (decided 2026-12-16)

**Priority (decided 2026-12-17): check-arch at 0 by the morning.** First the items that clear violations: fence or
remove the 7 `unsafe` sites, split `theta-api/src/nash.rs` (API audit), and the documented size exception for
`theta-pio/src/session.rs`; then switch `--strict` on in the test run. The other phase 6 items follow.

On top of the phase 6 row (strict check-arch, Miri on `unsafe`, file splits, Linux / Windows compile checks, final
benchmark comparison):

- **API audit:** classify theta-api's ~24.6k lines (operation glue vs feature logic), move remaining feature logic into
  theta-study / theta-play, including the postflop session layer (`postflop.rs` + `postflop/engine.rs`, ~3k lines) so
  theta-study runs without a host; extend check-arch to catch feature logic in theta-api.
  **Timing for the audit's moves (decided 2026-12-17):** no full A/B. Instead a ~10-minute spot check under the
  benchmark lock on the API-level cases the move touches (a flop report, a Play re-solve, `postflop_solve` through the
  API, reopening a saved solve), plus a feature check: each crate's enabled cargo features (`cargo tree -e features`)
  identical before and after, so no SIMD / GPU path is lost silently. Phase 6's final benchmark against the phase 0
  baseline still covers everything.
- **HRC mode as an explicit engine option:** the 34 engine sites that read `theta_runtime::compat`
  (`results/refactor_phase3_hrc_2026-12-16/hrc_mode_checks.md`) take it from their settings instead of a global.
- **Right after the refactor, not in phase 6** (decided 2026-12-16 late: finish by Thursday noon): the next four
  items.
- **Clippy gate:** run `cargo clippy --workspace --all-targets`, fix or justify every finding, then add
  `-D warnings` to `scripts/integrate.sh`.
- **Settings structs:** replace the 36 `#[allow(clippy::too_many_arguments)]` functions' parameter lists with named
  settings structs (A/B on hot paths).
- **Coverage:** measure once with `cargo llvm-cov`, list uncovered engine code by importance, add tests where it
  matters (rare rake / ante / bounty / ICM paths, error paths).
- **App type checks:** `// @ts-check` with JSDoc types in the app's JavaScript, starting with the range editor, node
  views and API calls; a check step in the smoke run.
- **`theta-pio/src/session.rs` stays one file** (decided 2026-12-16): the Pio command layer is compatibility code that
  changes rarely; splitting its 21k lines is not worth the time. check-arch gets a documented size exception for it
  (strict mode stays on for every other file).
- Smaller items found on the way: Pio helpers out of theta-cards into theta-pio; 3-way time estimate recalibrated
  (`postflop_multiway` golden, estimate fields only); resource limits shown by `theta tune`; `bench.sh` takes its lock
  first and then waits for a quiet machine; merge the two 3-way scratch structs; explain the 34 MB of the Pio-walk
  footprint not yet accounted for (`results/refactor_phase3_pio_2026-12-16`).

## Status

- **The refactor is complete** (2026-12-17). Every phase 0-6 is merged on main (6ad372e); check-arch `--strict`
  is at 0 violations and gates every merge. **Final benchmark** (`scripts/bench.sh ab` of the phase 0 commit b09eefc
  against 6ad372e, the whole suite, alternating, 3 repeats and 5 for the flagged cases, quiet machine):
  every answer identical (play100's settings text excepted: the approved blind-first BB-ante wording); no change
  allowed by the accuracy contract moved a benchmark answer (the DE-ICM window is bit-identical; EQR and the 3-way
  work touch no case of the suite). Faster: MTT ICM trees mtt1000 -39 % wall / -48 % CPU, mtt150 -17 % / -43 %
  (DE-ICM window), the flop report -9.6 % wall at equal CPU, FGS depth 1 -9 to -14 % wall; everything else within 2 %
  (K72r 111.3 -> 112.1 s, CPU -0.1 %). Private memory equal; FGS depth 3's peak moves with thread timing on both
  builds (fgs_ft8nl_3 higher, fgs_ft9_3 lower), the tiny processes carry +0.3 MB of shared evaluator pages. No code
  regression. The Pio walks' +2.3 % CPU after the Mutex -> RwLock change is refuted on the quiet machine (median CPU
  -1.3 %, footprint -46 MB, replies identical).
  [results/refactor_final_2026-12-17/](../results/refactor_final_2026-12-17/README.md).
- **Phase 6, smaller items: done** (2026-12-17). Pio's helpers (board suit classes, `calc_eq` equity,
  `parse_board_pio`) moved from theta-cards to theta-pio; the 3-way time estimate recalibrated (estimate / measured
  CPU 2.4-5.4x -> 0.86-1.22x; `postflop_multiway` golden re-recorded for the estimate fields only); `theta tune`
  keeps to its time and memory on a busy machine (quick profile under load 17-18 s -> 10-13 s); `bench.sh` takes its
  lock first; one 3-way scratch struct; the unexplained ~34 MB of the Pio walks were std `Mutex`es allocating a
  pthread mutex per decision on macOS (now `RwLock`s: K72r -45.7 MB); ARCHITECTURE names theta-save, theta-hrc and
  theta-script as the code has them; tests remove their temporary folders (`theta_runtime::tempdir::TempDir`).
  [results/refactor_phase6_small_2026-12-17/](../results/refactor_phase6_small_2026-12-17/README.md).
- **Phase 6, HRC mode as an explicit engine option: done** (2026-12-17). The 34 engine and foundation sites that read
  the process-wide `theta_runtime::compat` take a `Compat` from their caller: the hand's `HandSetup::compat` (copied
  into the betting state, valuation, FGS tables, Monte Carlo dealers and line statistics) or an argument (range
  parsing, ranked fill, equity tables, bunching panel, MTT ICM). Only the edges read `THETA_COMPAT` / `compat::mode()`;
  check-arch rule 6 `compat` keeps engines and foundations from reading it. Process-wide caches filled from the first
  mode (Nash's dense tables, FGS's tables, the leaf net's strengths) are per mode. A test solves the same hands in
  both modes in one process, also at the same time on two threads. Code moved, not changed: no golden re-recorded.
  [results/refactor_phase6_hrc_option_2026-12-17/](../results/refactor_phase6_hrc_option_2026-12-17/README.md).

- **Phase 6, API audit: done** (2026-12-17). `theta-api/src/nash.rs` is split (largest part 1,058 lines); the engines'
  result types are named as results (`ExploitResult`, `WhySplit`) and their display text moved to theta-study; the
  heads-up postflop session layer is theta-study's `spots` (the flop report, turn cards and villain model run without
  a host), with the equity argument, cash presets, GTO Wizard ranges and bunching; nash's plots and Filter by Edge /
  Quick Graph went to theta-study, HRC's FGS depth rules to theta-hrc, the build hooks to `theta_runtime::control`.
  theta-api 24,705 -> 19,087 lines. check-arch gains a size rule for theta-api (no file over 1,000 lines outside a
  documented list). The remaining feature logic in theta-api, listed with its blockers, and the checks:
  [results/refactor_phase6_api_2026-12-17/](../results/refactor_phase6_api_2026-12-17/README.md).

- **Phase 5 (one GUI): done** (2026-12-16, alongside phases 1-4). Classic, Studio, Lab and the first postflop page
  were inventoried function by function (`results/gui_merge_2026-12-16/inventory.md`: 42 in the app, 147 ported, 27
  obsolete with reasons), the missing ones ported into the app, and the old views deleted with their assets (about
  25,000 lines); their addresses redirect to the app. Gates: a jsdom smoke run of every page and dialog
  (`results/gui_merge_2026-12-16/smoke/`) and golden cases for every API call shape the GUI makes
  (`gui_nash_session`, `gui_load_session`, `gui_misc_args`).
- **Phase 0 (safety net): done** (2026-12-16). Baseline, checklist and soak numbers:
  [results/refactor_baseline_2026-12-16/](../results/refactor_baseline_2026-12-16/README.md).
- **Phase 1 (foundations): done** (2026-12-16). [theta-cards](../crates/theta-cards/README.md),
  [theta-payout](../crates/theta-payout/README.md) and [theta-runtime](../crates/theta-runtime/README.md) exist and
  hold the one implementation of each foundation concept; theta-core, theta-postflop and theta-multiway re-export
  them under their old paths. Exhaustive evaluator equivalence (`scripts/eval-exhaustive.sh`), the range / card-text
  golden (`golden_ranges`), the suit-isomorphism agreement test, benchmarks, the disagreements found and the
  remaining checklist (32 violations, duplicate foundations 0):
  [results/refactor_phase1_2026-12-16/](../results/refactor_phase1_2026-12-16/README.md).

- **Phase 2 (engines): done** (2026-12-16). theta-core is [theta-preflop](../crates/theta-preflop/README.md)
  (theta-realize merged in as `realize`; hand histories stay inside until phase 3); theta-multiway is
  theta-postflop's 3-player mode `multiway` on the engine's arenas, with the same answers bit for bit on the standard
  3-way spots, CPU time equal and up to 25 % less memory; the operation's JSON is theta-api's `postflop::multiway`. Neither engine depends on the other (the
  realization flop solve and the 3-player hand-end valuation are handed in by theta-api). Play's matrix DCFR,
  rare-line marking, preflop memory prices, the live Monte Carlo sampling part and the exploit / trust / why maths
  moved from theta-api into the engines. check-arch 32 -> 20 violations (deps 11 -> 6, api-solver 9 -> 4, unsafe
  9 -> 7). One golden re-recorded (the 3-player memory estimate). Gates, the 3-way comparison, benchmarks with an
  A/B against 055da91: [results/refactor_phase2_2026-12-16/](../results/refactor_phase2_2026-12-16/README.md).
- **Phase 3, Pio part (theta-pio): done** (2026-12-16). theta-upi is the crate [theta-pio](../crates/theta-pio/README.md)
  (the program is still `theta-upi`) and holds the Pio code that was in the engine: PioSOLVER's walks (`walk`), Pio's
  river order, node sizes, preflop tables and AVX emulation. The engine's node types hold no Pio fields: Pio's
  per-decision state is kept beside the tree in `PioGame` (keyed by `ActionNode::id`, stamped with
  `Game::tree_stamp`), what theta's kernels honour is engine state (`frozen`, `incentives`, `locked`). The 16-bit
  storage body moved into the node arena (phase 2's open item). UPI output and `.cfr` byte-identical, no golden
  re-recorded, theta-check unchanged, the postflop A/B against 909b398 within noise; check-arch 20 -> 18 (deps 6 -> 5,
  size 3 -> 2), and a new check that the engine's node types hold no Pio field. Results:
  [results/refactor_phase3_pio_2026-12-16/](../results/refactor_phase3_pio_2026-12-16/README.md). theta-hrc is the
  other part of phase 3 (theta-history came with phase 4).

- **Phase 4 (services and thin API) and phase 3's theta-history: done** (2026-12-16).
  [theta-history](../crates/theta-history/README.md) (hand histories, tracker rows, the VAULT reader; a PHH reader
  designed in its README), [theta-study](../crates/theta-study/README.md) (flop reports, My Hands, line stats,
  quizzes, player models, the review of imported hands; its postflop solves run on the API's sessions through
  `theta_study::host`) and [theta-play](../crates/theta-play/README.md) (Play vs theta, no theta-api) exist;
  theta-api is the operation registry (theta-api 35,142 -> 24,556 lines). One resource manager
  (`theta_runtime::registry`) owns every in-memory registry: open solves under a memory budget (idle ones spill to a
  `.theta` file and come back on use), LRU on the report cache and Play's blueprints, expiry for idle locks and
  finished jobs. Soak, same test on old and new code: after closing, the old code stays +29 / +56 MB above the
  reference, the new one -28 / -7 MB under its budget (flat through the run). Goldens identical but for the owner's
  approved text change (old crate names, the realization cache's new place in theta's cache directory, with a
  one-time move); theta-check unchanged; the A/B of the API-level cases equal in CPU time and memory, the same
  answers; check-arch 18 -> 10 (deps 5 -> 1, api-solver 4 -> 0). Results:
  [results/refactor_phase4_2026-12-16/](../results/refactor_phase4_2026-12-16/README.md).

- **Phase 3, HRC part (theta-hrc): done** (2026-12-16). theta-save is split: it keeps theta's own save of a Monte
  Carlo hand (the save model, `.theta`; [theta-save](../crates/theta-save/README.md), layer 1 beside the preflop
  engine) and [theta-hrc](../crates/theta-hrc/README.md) takes HRC's side on top of it: `.hrcz` / `.hrcv`,
  `settings.json`, reading and writing either format and `convert`, the viewer, HRC's edits, a solver from a saved
  hand (`HrcSave`), HRC's data files (from theta-library) and the port's side of the HRC comparisons (examples and
  replay tests from theta-preflop). theta-save does not depend on theta-hrc; no re-export. HRC mode inside the
  engines stays `theta_runtime::compat` (34 checks listed). Code moved, not changed: every golden, the HRC fixtures
  and theta-check unchanged, `.hrcz -> .theta -> .hrcz` byte-identical, the save-format A/B against 909b398 within
  noise; check-arch 10 -> 9 (deps 1 -> 0). Results:
  [results/refactor_phase3_hrc_2026-12-16/](../results/refactor_phase3_hrc_2026-12-16/README.md).

## Decisions (2026-12-15)

- One GUI: the app (`/app/`). Port what only Classic / Studio / Lab have, then delete those views.
- Crates are split and renamed as in ARCHITECTURE.md (internal names only; the `theta` command, API and file
  formats stay the same).
- Portability check: install the x86_64 Linux and Windows Rust targets (rustup) for compile checks in phase 6.

## Effort

About 3–4 days of agent time in total; phase 2 and phase 3 are the largest. Each phase ends merged and pushed,
so theta is usable throughout, and a phase can be paused at its boundary.

## After the refactor

New features (batch runner for many sims, LBR strength tests, multiway abstraction, Badugi) are built on this
shape: foundations from `theta-cards`, solving in an engine, features in a service crate, a thin operation in
`theta-api`, goldens and docs in the same change.
