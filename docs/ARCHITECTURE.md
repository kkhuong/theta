# theta architecture (set 2026-12-15, reached 2026-12-17)

The refactor in [REFACTOR_2026-12.md](REFACTOR_2026-12.md) moved theta to this shape (complete 2026-12-17; final
benchmark against the phase 0 baseline: [results/refactor_final_2026-12-17](../results/refactor_final_2026-12-17/README.md)).
New work follows these rules; `scripts/check-arch.sh --strict` enforces them (a gate of `integrate.sh`,
`test-affected.sh` and CI, at 0 violations).

## Principles

1. **One implementation per concept.** Cards, card sets, ranges, the hand evaluator, suit symmetry, equity, card
   removal (bunching) and payout maths (ICM, bounties, satellites) exist once, in the foundation crates.
2. **theta's own internals; compatibility at the edges.** Engines use theta's own data layout. Pio (UPI, `.cfr`)
   and HRC (`.hrcz`, HRC-exact behaviour) are separate crates that translate at input and output. Engines never
   depend on them.
3. **Algorithms live in engines; the API only orchestrates.** Anything that solves, searches, samples or computes
   a strategy or EV is in an engine or service crate, callable without the API. `theta-api` holds operation
   names, schemas, docs, validation, sessions, caching and JSON.
   Engines return numbers and enums; display text (labels, names of kinds, sentences) belongs to services,
   compatibility crates and the app (refactor phase 6).
4. **Dependencies point down.** A crate depends only on crates in lower layers (table below).
5. **Externals are contracts.** CLI commands, API operations and their JSON, UPI output, and file formats are
   pinned by golden tests. Changing one is a deliberate, documented change with a version bump where it applies.
   Program names are one of them: `programs.toml` (prefix and names), enforced by check-arch group 7.
6. **Portable.** x86_64 and aarch64; Linux, Windows, macOS. No platform-specific code without a portable fallback;
   machine-dependent knobs come from the tuner (`theta-runtime`), not constants.
7. **Measured.** Engine changes keep or improve the benchmark suite (`scripts/bench.sh`); results are logged in
   `results/`.
8. **Accurate, not bit-identical (decided 2026-12-16).** Outside the compatibility modes, a speed change may change
   the last bits of an answer: summation order, fused multiply-add, per-CPU SIMD, a faster `exp`, f32 or 16-bit
   storage where precision allows. It is judged by this contract instead of "same bits as before":
   - **Deterministic:** the same inputs, build, machine and thread count give the same bits (tests and
     reproducibility depend on it). Where a result depends on scheduling (lock-free Monte Carlo), say so in its
     docs, and `threads: 1` with a seed stays repeatable.
   - **Accurate:** against an f64 reference of the same calculation (the code before the change), preflop and ICM
     EVs within 1e-9 relative (1e-12 of the prize pool for ICM), strategy frequencies within 1e-6, push / call
     thresholds identical except where the two actions' EVs are within 1e-9, FGS results within 4 decimals;
     postflop exploitability at the stopping point no worse, theta-check (river_polar, river_srp, turn_srp)
     passing, and strategies within the solver's own convergence noise. Monte Carlo results within 3× the spread
     of two default runs.
   - **Iterative solvers (decided 2026-12-16):** fictitious play and CFR amplify a last-bit change into a different
     point of the same convergence band: near-indifferent hand classes can change their mix, and EVs move by up to
     the solver's own error. There the bars above (1e-6 strategies, 1e-9 EVs) are replaced by solution quality,
     with accuracy kept high by checking more, not less:
     - **Reference:** both the old and the new code are compared with a much longer solve of the same spot (at
       least 10× the iterations, old code). The new result must be no further from it than the old one, in EVs
       and in exploitability (best-response gain per player).
     - **Exploitability** at the stopping point no worse than the old code's, on every benchmark and golden spot.
     - **EVs** move by less than the measured convergence error (the old code's own distance from the reference),
       and never more than 1e-4 relative.
     - **Strategy differences** only at classes whose actions' EVs are within that error of each other, with the
       list of moved classes and their EV gaps logged in `results/`. A moved class with a clear EV gap fails.
     - **Robustness:** at least two other last-bit perturbations (thread count, seed or a reordered sum) land in
       the same band; thresholds, FGS end equities and ICM values keep the deterministic bars above.
     - Changed goldens are re-recorded deliberately, and the change is listed with its measured gain. A change ships
       only for a measured speed-up worth the churn (about 20 % or more on the affected solves).
   - **Precision where it matters:** sums that decide an answer stay f64 or compensated (the showdown sums, GTOpen
     #219); reduced precision only for storage or where the measured error is inside the bars above.
   - **Exact where promised:** HRC mode (`THETA_COMPAT=hrc`; inside the engines the explicit option
     `HandSetup::compat`) stays bit-exact with HRC and keeps HRC's order of
     operations; Pio / UPI output stays byte-identical; file formats are unchanged.
   - **How it is checked:** golden tests compare to 9 significant digits; benchmark answers are compared within
     these tolerances, not as hashes; each change logs its measured error and its before/after timings in
     `results/`. Refactor moves (code moved, not changed) still keep the same bits: that is how a move proves it
     changed nothing.
9. **Safety layer first, then the fastest code (decided 2026-12-17).** Every new engine feature and every speed change
   is built in this order: (1) its safety layer: a safe reference implementation, differential tests against it,
   invariants checked where the data is built, debug assertions (on in the `fast-test` profile), and the checks below
   that apply; (2) then the fastest implementation, `unsafe` included, where an A/B shows it pays (about 2 % or more on
   the affected benchmark). `unsafe` lives only in named modules with a `SAFETY:` note per block, Miri tests where Miri
   can run, and an AddressSanitizer run at phase ends. **Speed wins over compiler-checked safety** (decided
   2026-12-17): use compile-time guarantees (index types, array sizes that make an index impossible to overflow,
   invariants checked at construction) when they cost nothing; when a faster form exists, use it, and establish its
   safety with our own tools instead of the compiler: Kani proofs of the `unsafe` blocks, Miri, sanitizers,
   differential tests against the safe reference, custom invariant checkers, and AI review of every `SAFETY:` claim
   against the code that builds the data.

## Layers and crates

| Layer | Crate | Owns |
|---|---|---|
| 0 Foundations | `theta-cards` | Card, CardSet, Board, combo index (1326), hand classes (169) and grid order, Range (HRC and Pio syntax, weights), 5–7-card evaluator, suit isomorphism (HRC's canonical forms: preflop and boards), hand categories (made hands, draws), card removal / bunching |
| 0 | `theta-payout` | Payout structures, ICM (Malmuth–Harville, by place), DE-ICM / MTT field, bounties (PKO, KO, mystery), satellite seats, chip / $ units |
| 0 | `theta-runtime` | Tuning (`tuning.json`), threads, memory budget, cancel tokens, progress (`control`), the one error type (`error`; what one means to a person: `fault`), the resource manager (`registry`), system info, HRC mode (`compat`: the `Compat` option engines take, and the process-wide mode only the edges read), Java-exact maths (`jmath`), the cache directory |
| 1 Engines | `theta-preflop` | Preflop trees and betting rules, equity tables, Nash solvers (enumerated and Monte Carlo), FGS, MTT / satellite / bubble spots, preflop restricted Nash response, realization / continuation (was `theta-realize`), rare-line marking, memory estimates, Play's preflop blueprint solver |
| 1 | `theta-postflop` | The exact postflop engine for 2 and 3 players: trees, arena storage, solve kernels, CFR variants, best response and exploitability, locks, player-model locks, trust (RNR), why-decomposition, exploit results, GPU path, value-net hooks, theta's own saves (was `theta-postflop` + `theta-multiway`) |
| 1 | `theta-save` | theta's own save of a hand solved with the Monte Carlo engine: the save model (`Save`: settings, state, tree, what every node has learned; `Save::of_solver`) and the `.theta` format (`native`). Beside the preflop engine, as theta-postflop's own save is inside that engine; the model is also the content of HRC's `.hrcz`, but theta-save does not depend on theta-hrc |
| 2 Compatibility | `theta-pio` | UPI interpreter, `.cfr` read/write, Pio tree walks and rounding, Pio preflop tables, Pio's board suit classes, `calc_eq` equity and board text (was `theta-upi` + Pio code in the engine and, since phase 6, in theta-cards) |
| 2 | `theta-hrc` | HRC's files on top of theta-save: the `.hrcz` / `.hrcv` container, HRC's `settings.json`, save files of either format and `convert`, the viewer, HRC's edits of a saved hand, `HrcSave` (a solver that continues a saved hand), HRC's data files (`structures.json`, `htmlexport.template`), the FGS depth rules of HRC's preferences (`fgsdepth`), the port's side of the HRC comparisons (examples, replay tests). HRC-exact behaviour inside the engines (`THETA_COMPAT=hrc`) is an engine option, not this crate's |
| 2 | `theta-script` | HRC's tree-building scripts: runs an HRC JavaScript sizing script (QuickJS, sandboxed) and hands theta-preflop's tree builder its `CustomRules`, with HRC's argument and result conversions. Its own crate beside theta-hrc (check-arch counts it as part of theta-hrc's layer); used by theta-api |
| 2 | `theta-history` | Hand-history parsing, tracker import, VAULT reader (a PHH reader is designed in its README) |
| 3 Services | `theta-study` | The 2-way postflop sessions (`spots`: open spots, solve, nodes, locks, save / load, UPI, exploit tools), the `equity` argument, flop reports (sets, by class, compare, best size, turn cards, In short, queue runner), My Hands review, line stats, quizzes, the range library (`theta-library`, for now its own crate), player models (profiles, VAULT builder), the review of imported hands, the study modes (Fast / Default, `mode`) and fast packs (`packs`) |
| 3 | `theta-play` | Play vs theta: rules, sessions, the bot (blueprint, safe re-solving), tournaments, hand grading. Usable alone (website) |
| 4 Interfaces | `theta-api` | Operation registry: names, schemas, docs, validation, sessions, cache, JSON |
| 4 | `theta-cli`, `theta-server`, `theta-desktop`, `theta-tracker` | The `theta` command, HTTP server + the one web GUI + MCP, the desktop shell, HRC's tracker import program |
| tools | `theta-check`, `theta-update` | Checks against Pio's results and postflop-solver; updates |

**Status:** the three foundation crates exist (refactor phase 1, 2026-12-16): `crates/theta-cards`,
`crates/theta-payout`, `crates/theta-runtime`, each with a README. Every crate uses their one implementation of
each concept; theta-preflop re-exports them under their old module paths (`theta_preflop::cards`,
`theta_preflop::equity`, `theta_preflop::tuning`, ...).

The two engines exist (refactor phase 2, 2026-12-16): `crates/theta-preflop` (was theta-core, with theta-realize
merged in as `realize`; hand-history parsing, `history`, stays inside it behind its module boundary until phase 3's
theta-history) and `crates/theta-postflop`, whose 3-player mode `multiway` replaced the crate theta-multiway (on the
engine's arena storage; the operation's JSON is theta-api's `postflop::multiway`). Neither engine depends on the
other: equity realization's flop solve is a function of theta-postflop (`realize::solve_flop_evs`) that theta-api
hands to theta-preflop's `realize::compute`, and the 3-player mode values hand ends through a
`multiway::payoff::EndValue` that theta-api builds from theta-preflop's `Valuation`. Solver code moved out of
theta-api in phase 2: Play's matrix DCFR (`theta_preflop::play_matrix`), rare-line marking (`theta_preflop::rare`),
preflop memory prices (`theta_preflop::memory`), the live Monte Carlo sessions' sampling part
(`theta_preflop::mc::live`), and the exploit / trust / why maths (`theta_postflop::exploit`). Model fitting, Play's
exact re-solve driver and the preflop model locks stay in theta-api until phase 4 (theta-study, theta-play).

`crates/theta-pio` exists (refactor phase 3, 2026-12-16; [README](../crates/theta-pio/README.md)): theta-upi renamed
(the program is still `theta-upi`, the command `theta upi`) plus the Pio code that was in the engine: PioSOLVER's walks
(`v4_small`, `v4_large`, `pio_cfr`, `original_pio`, their partial solves and per-node helpers; `walk`), Pio's river
order, node sizes, preflop count tables and AVX emulation. The engine's node types hold no Pio fields: Pio's
per-decision state (combo-lock bytes, the v4 walks' rows) is kept beside the tree in theta-pio's `PioGame`, keyed by
`ActionNode::id` and stamped with `Game::tree_stamp`; `MARKED` / `DEAD_BRANCH` by node path. What theta's kernels honour
is engine state with engine names (`ActionNode::frozen`, `incentives`, `locked`), set by theta-pio when a UPI command
sets the Pio flag. The walks read and write the engine's arena rows directly (action-major is Pio's layout) and use
its f64 terminal values. theta-history came with phase 4.

The services and the thin API exist (refactor phase 4, 2026-12-16): `crates/theta-history` (hand-history parsing, was
theta-preflop's `history`; tracker rows; the VAULT reader; the import view), `crates/theta-study` (flop reports, My
Hands, line stats, quizzes, player models, the review of imported hands; theta-library is its library part) and
`crates/theta-play` (Play vs theta, built and tested without theta-api). theta-api lists the operations (names,
descriptions, schemas), parses arguments, dispatches, and keeps the sessions (open postflop spots, live preflop
sessions, jobs), the solve cache and the JSON of the operations whose work is an engine's. A service keeps an
operation's argument type and schema beside its work where it has one. The study services solve on the API's postflop
sessions through `theta_study::host` (theta-api installs itself); theta-preflop's FGS review takes a `ReviewHand`
that theta-study builds from a parsed hand, and decision grading is `theta_preflop::grade` (Play and My Hands, which
may not use each other). **One resource manager** (`theta_runtime::registry`) owns every in-memory registry: open
postflop spots under a memory budget (idle ones spill to a `.theta` file and come back on use), LRU limits on the
report cache and Play's blueprints and solves, expiry for idle per-session locks and finished jobs
([crates/theta-runtime/README.md](../crates/theta-runtime/README.md)). The cancel flag and progress function of a
running operation are `theta_runtime::control`. **A setting that is one of a few words is an enum** (`theta_runtime::choice`), read where the call or the
file comes in: its words are said once, another word is an error that lists them, and "auto" is a value of what is asked (`Asked<T>`), of no enum a solver works by.

The API audit (refactor phase 6, 2026-12-17; [results](../results/refactor_phase6_api_2026-12-17/README.md)) moved
the 2-way postflop session layer (theta-api `postflop.rs` and `postflop/`: open spots, solve, nodes, locks, save /
load, UPI, the exploit tools, play as model, the equity model, bunching) into theta-study's `spots`, with what it
needs (the `equity` argument, the cash presets, GTO Wizard ranges); the build hooks went to `theta_runtime::control`.
The study services now solve on those sessions directly; `theta_study::host` is left for other operations through the
solve cache and the API's saved and live Monte Carlo hands. theta-api keeps the operation list and dispatch, the
3-player mode's JSON (`postflop::multiway`) and the preflop operations' glue.

The HRC compatibility crate exists (refactor phase 3, HRC part, 2026-12-16): `crates/theta-hrc` holds HRC's `.hrcz` /
`.hrcv` container and `settings.json`, reading and writing save files of either format and converting between them,
the viewer, HRC's edits of a saved hand, a solver from a saved hand, HRC's data files (`structures.json`,
`htmlexport.template`) and the port's side of the HRC comparisons (examples and replay tests). It builds on
`crates/theta-save`, which is theta's own save of a Monte Carlo hand: the save model (`Save`) and the `.theta`
format, beside the preflop engine (layer 1, as theta-postflop's own save is in that engine); theta-save does not
depend on theta-hrc. HRC-exact behaviour inside the engines and foundations is an explicit engine option, since engines may not depend on
theta-hrc: a `theta_runtime::compat::Compat` value on the hand (`HandSetup::compat`, copied into the betting state,
the valuation, the FGS tables, the Monte Carlo dealers and line statistics) or an argument (range parsing, equity
tables, the bunching panel, MTT ICM). Only the edges (programs, server, theta-api, services, compatibility crates,
tests) read the process-wide mode (`compat::mode()`, `THETA_COMPAT`) and pass it in; check-arch rule 6 keeps the
engines and foundations from reading it (refactor phase 6; the 34 checks and where each takes the mode from:
`results/refactor_phase6_hrc_option_2026-12-17`). theta-script (HRC's tree scripts, layer 2 beside theta-hrc) and theta-library (the Sims Library: theta's library index, the user's reference packs, search; HRC's structure and
range libraries, exports; layer 3, theta-study's library part) are still their own crates.

Allowed dependencies: a crate may use any crate in a lower layer. Within layer 0, `theta-cards` and
`theta-payout` may use `theta-runtime`, and nothing else in the layer. Same-layer edges allowed: `theta-preflop` →
none; `theta-postflop` → none (preflop-in-postflop and postflop-in-preflop go through `theta-study` /
`theta-api`); `theta-study` → `theta-play` not allowed (and the reverse not allowed). Interfaces may use services,
engines, compatibility and foundations.

## GUI

One web app (`/app/`; `/` leads there). The older views (Classic, Studio, Lab, first postflop page) were merged into
it and removed in phase 5 (2026-12-16; inventory in `results/gui_merge_2026-12-16/inventory.md`). The GUI calls API
operations only and never re-implements solver rules; every API call it makes is covered by `golden_api`
(`results/gui_merge_2026-12-16/coverage.mjs` checks the operations and argument keys).

## Guardrails

- `scripts/check-arch.sh`: dependency direction, single ownership of the foundation concepts (no second
  `struct Card`, `fn parse_card`, evaluator, `Range`, ICM, bunching outside their crate), no solver code in
  `theta-api` (no regret / strategy-sum state, no CFR loops, and no source file over 1,000 lines outside a short
  documented list: operation glue is small, a big file is feature logic coming back), `unsafe` outside the allowed modules, file-size
  warning above 3,000 lines (documented exceptions in the script with their reason: `theta-pio/src/session.rs`, the Pio
  command layer, stays one file), and no engine or foundation crate reading the process-wide HRC mode (HRC mode is
  an explicit option there, refactor phase 6). It maps today's crates to their target layer (table in the script's header).
  Report mode (default) prints the violations as a checklist and exits 0; `--strict` exits 1 on any and is a
  gate of `scripts/integrate.sh`, `scripts/test-affected.sh` and CI since phase 6 (main reached 0 violations); `--out FILE` also writes the list. Phase 0's list:
  `results/refactor_baseline_2026-12-16/arch_violations.txt`.
- `scripts/bench.sh`: the one benchmark entry point (`list`, `run BIN_DIR OUT_DIR`, `compare BASE NEW`):
  postflop K72r / turn / river / report / Play / save / concurrent solves and preflop tables / FGS / MTT /
  nash6 / Monte Carlo / Play blueprint / concurrent runs, medians of 3 under the shared benchmark lock (taken first, then a quiet machine; `bench.sh lock CMD` holds it
  around a build too), with answer fingerprints. `compare` flags more than 3 % time, 2 % memory and any changed fingerprint against
  `results/refactor_baseline_2026-12-16/`. `scripts/soak.sh`: memory of one long-running API process.
- Golden tests: every API operation (fixture inputs → normalised JSON), CLI commands, UPI scripts, file formats
  (`.cfr`, `.hrcz`, model and library files). How to run and when to re-record: [agents.md](agents.md),
  "Golden tests and the refactor safety net". Pio (`.cfr`) and HRC (`.hrcz`) files stay compatible.
- Saves ([reference/saves.md](reference/saves.md)): a file says how it was built, and opening builds that before anything else. Every shape goes
  through a round trip, and the files of earlier days stay in the tests (since 2026-12-25; until then `.theta` had no reader for older versions).
- **One setup of a spot** (the owner, 2026-12-26; check-arch group 11, `scripts/check-setup.sh`): what a two-player spot is built from is one list, `theta-study/src/spots/resolved.rs` (its tree, hands and rake: `theta-postflop/src/inputs.rs`; a program that solves many spots of its own: `resolved::Parts` and `Inputs::game`); a new
  solve fills it in, a file has it, and one function builds from it. No other code gives a solver its tree, rake, payoffs, bunching or trust: the places that still do are on
  `scripts/setup_places.txt` with the part of the work in which they go, and may only get fewer. A hand before the flop has the same: the list is
  `theta-save/src/inputs.rs`, the function that builds from it `theta-save/src/setup.rs`; a file's hand, which has its tree, is built in `theta-hrc/src/lib.rs`.
- **One table of environment variables**: `theta_runtime::environment` has a row for every `THETA_` variable (type, values, default, who it is for,
  when it is read) and is the only place that reads them; a program checks them all at its start. `docs/reference/environment.md` is made from it.
- **What was cleaned up does not grow back** (the owner, 2026-12-30; check-arch group 14, `scripts/check-repeats.sh`): per crate, the lines that
  read a value by text, compare a choice by text, or write out a list of positions may only get fewer (`scripts/repeats_counts.txt`). New code
  reads a field, matches an enum, asks the one list. After a clean-up run `--lower`; a number that goes up needs its reason in the commit message.
- **No code twice** (the owner, 2027-01-01; check-arch group 15, `scripts/check-copies.mjs`): copied code in the crates and the app's js, renamed copies too. A
  copy that is new since origin/main fails, with every place named; what main has may only get less (`copied` in `scripts/repeats_counts.txt`, group 14;
  `--list` shows them). Before a merge, `--against BRANCH...` compares the waiting branches with main and with each other. Two places that have to stay two
  are on `scripts/copies_kept.txt` with the reason. The same job written differently is not seen: look for it before writing a helper.
- `unsafe` only in these modules (refactor phase 6; `scripts/check-arch.sh` group 4 names exactly these files), and
  **every site behind the unsafe gate** (decided 2026-12-17; check-arch group 8, `scripts/check_unsafe.py`): listed in
  `safety/unsafe_sites.toml` with its `SAFETY:` invariant, its safe variant (the `checked-kernels` feature of
  theta-postflop and theta-preflop selects it; same answers, bit for bit), a random-input differential test against
  it, Miri tests or Kani proofs (or a written reason why neither can run), and AddressSanitizer coverage; a module
  that maps files also lists its validation at load. One unsafe operation per block with a `// SAFETY:` comment
  (the modules deny clippy's `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`); the heavy checks
  (Miri and ASan on the touched modules, `scripts/unsafe-checks.sh`) run in `scripts/integrate.sh` when a merge
  touches one. Sites older than the gate wait on the burn-down list `safety/burndown.txt`, which may only shrink
  (target 0). How to add a site: [agents.md](agents.md) §9. OS calls, file mapping, inline assembly and the GPU
  cannot run under Miri and are marked `#[cfg_attr(miri, ignore = "...")]` with the reason. The modules:
  - `theta-postflop`: `arena.rs`, `simd.rs`, `avx_*.rs`, `gpu.rs`, `gpu_subtree.rs`, `gpu_cubecl.rs` (the solver's memory, SIMD kernels, GPU;
    `simd.rs`: four f64 lanes in one AVX register, in builds for processors that have it, since 2026-12-24)
    and `sweep.rs`, the fast kernel's showdown sweep: a sanctioned exception for speed (decided 2026-12-17). Its reads
    are unchecked as in postflop-solver because the bounds-checked version, with the same bits, cost K72r 2.9 % CPU
    (6.7 % wall); each read has a `SAFETY` note and a `debug_assert!` bounds check, which runs in every test run
    (the `fast-test` profile has debug assertions on) and under Miri. The rest of `fast.rs` is safe code.
  - `theta-preflop`: `native/mapped.rs` (the preflop tables' file mapping; its view as `f64`s is checked).
  - `theta-runtime`: `os.rs` (every OS call of theta's own: memory and CPU figures for `sysinfo`, the working set on
    Windows, stop signals and console events, used by theta-website) and `scoped.rs` (`ScopedHook`: a borrowed callback
    lent to deeper calls on the same thread, as theta-api's live Monte Carlo sessions use between chunks of deals).
  - `theta-pio`: `os.rs` (the UPI session's memory queries, the cycle counter, the C library's error texts).
  - `theta-script`: `snapshot.rs` (a position that owns its hand setup: one self-reference).
- Docs rule (CLAUDE.md) unchanged: every feature updates USAGE / reference docs in the same change.
