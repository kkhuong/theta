# Night of 2026-12-14 (03:15–10:00): theta to a working version

Kevin's goal: theta works for preflop, postflop, ChipEV + ICM + FGS; best of pie-rs (HRC) and hiros-rs (Pio);
hardware-optimised; builds and runs on macOS, Linux, other Unix, Windows; correct (tested); usable through CLI, GUI,
MCP (AI agents are the main users). README with notes, trade-offs, assumptions.

## Workstreams and file ownership (agents running in parallel must not edit each other's files)

| Stream | Owner | Files it may edit | Goal |
|---|---|---|---|
| W1 postflop engine | agent `engine` | `crates/theta-postflop/**`, `crates/theta-check/**`, `results/engine_*` | faster than postflop-solver on the K72r benchmark, exact agreement kept (theta-check, tests); memory budget, compression; public API kept or only extended |
| W2 one interface | agent `api` | `crates/theta-api/**`, `crates/theta-cli/**`, `crates/theta-server/**` except `web/` (W6 since 04:45), `crates/theta-upi/**` | postflop operations (spot solve, strategy/EV queries, node lock, UPI pass-through) in the JSON API, so CLI, MCP, HTTP all get them; `theta` CLI subcommands |
| W3 platforms | agent `platform` | `.github/**`, `scripts/**`, `docs/PLATFORMS.md`, cfg-only fixes in crates not owned above (theta-core, theta-library, theta-save, theta-script, theta-data, theta-update, theta-desktop, theta-tracker) | `cargo check` for x86_64/aarch64 Linux, Windows (msvc/gnu), macOS x86_64/arm64; Linux build + full tests in Docker; problems in W1/W2 files are reported, not fixed |
| W5 multiway postflop | agent `multiway` | `crates/theta-multiway/**` (new), its line in workspace `Cargo.toml`, `results/multiway_*` | exact-cards 3-way (N<=4) postflop solver, ChipEV and ICM with side pots; JSON solve function for theta-api |
| W6 GUI | agent `gui` | `crates/theta-server/web/**`, `docs/GUI.md`, `results/gui_*` | modern, easy-to-use GUI: range viewer component, preflop and postflop study flows (inspired by HRC, Pio, GTOW, Octopi; no crawling of GTO Lab) |
| coordination, README, commits | main session | `README.md`, `docs/**`, `Cargo.toml` (workspace) | merges results, runs the full suite, commits checkpoints (`theta:` paths only) |

## Rules for every stream

- Read `theta/CLAUDE.md` first. Release builds only. Python is `snake`.
- Own target dir per stream (`CARGO_TARGET_DIR=$HOME/Code/theta/target-<stream>`, git-ignored)
  so builds don't block each other. Iterate with
  `CARGO_PROFILE_RELEASE_LTO=thin CARGO_BUILD_JOBS=4`; final numbers with the real profile.
- RAM: 18 GB shared by three streams. Keep a stream under ~5 GB; never let swap grow.
- Correctness first: every speed change keeps theta-check and the crate's tests passing; numbers compared, not eyeballed.
- Log measurements (before/after, settings) in `results/`.
- Don't commit; the main session commits.

## Added during the night

- 03:50 postflop ICM (Kevin): engine adds general-sum terminal payoffs (ChipEV or ICM); api exposes `equity: {model, payouts, stacks}` on postflop_solve.
- 03:55 multiway postflop (Kevin): new stream W5.
- 04:00 cash rake + Washington rules (Kevin): exist preflop in theta-api/src/cash.rs (wa-1-3, wa-3-5-10) and theta-core/src/tree/caps.rs; engine adds rake + the same caps to the HU postflop tree; api adds rake/caps/cash preset to postflop_solve; multiway adds both.
- 04:10 KO/PKO bounties postflop (Kevin): terminal values come from theta-core's Valuation (ChipEV+rake / ICM / MTT / FGS / KO / PKO from final stacks + busted_by); engine takes a per-terminal per-player value table; api and multiway build it; `equity` JSON identical to nash's.
- 04:20 satellites pre+postflop (Kevin): regular = flat-payout ICM (theta_core::satellite::payouts, done, tested); milestone/American = satellite::milestone_values (done, tested), EquityModel::Milestone variant to wire after the api stream (main session); api adds `model: satellite` sugar.
- 04:20 after everything (Kevin): refactor, clean, optimise; all cores with a threads setting; memory-efficient. One shared threads/memory setting across binaries.
- 04:35 GTOW range import (Kevin): theta_library::gtow (text, 1326 arrays, saved kk/1 trees; range at any line by actor), tested; api exposes `gtow_range` and GTOW ranges as postflop_solve inputs.
- 04:35 test failures explained (platform): theta lacked .cargo/config.toml THETA_COMPAT=hrc (pie had PIE_COMPAT); added, plus .githooks/pre-commit and pie's docs.
- 04:45 GUI (Kevin): range viewers, easy to use, modern, not AI-looking; new stream W6 owns theta-server/web.
- 05:00 documentation rule (Kevin): docs/USAGE.md task guide, docs/reference/* (pie README split), scripts/check-docs.sh; every stream documents its features.
- 05:10 range editor (Kevin) and node locking pre+postflop+multiway (Kevin): gui, api, engine, multiway briefed.
- 06:30 all of W1-W6 done; full suite 808 passed / 0 failed; 20bb Octopi check done (theta = pie within noise). New: W7 realize (exact postflop values into preflop: equity-realization tables from theta-postflop/multiway, iterated), W8 perf (MC work-stealing for P/E cores, one threads/memory setting, clean-up).

## Morning summary (2026-12-14, 09:00)

- Built tonight: one AGPL codebase from pie-rs + hiros-rs (+ postflop-solver techniques); postflop in API/CLI/HTTP/MCP;
  fast postflop engine (K72r 224 s vs postflop-solver 328 s, same value); ICM/KO/PKO/MTT/FGS/satellite payoffs
  postflop; rake + Washington caps everywhere; node locks pre/postflop/multiway; exact 3-way postflop; milestone
  satellites; GTO Wizard range import; estimates before runs; one threads/memory setting; new GUI app (range viewer,
  range editor, preflop and postflop study); usage docs + docs check; CI workflow; release channel config.
- Tests: 817 passed, 0 failed (`cargo test --release --workspace --exclude theta-check`); theta-check PASS on five spots.
- 20bb ChipEV vs Octopi/GTOW: theta = pie within Monte Carlo noise (results/octopi20_2026-12-14).
- Experimental: exact postflop realization in preflop moves the blinds the wrong way so far (results/realize_2026-12-14).
- Open: visual pass of the GUI (no browser tonight); first public release (repo kkhuong/theta not created); Linux test
  counts with the final tree (CI); ~200 MB of profiler logs in pushed history (rewrite needs a force push: Kevin's call).
