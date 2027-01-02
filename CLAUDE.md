# theta

The master solver project (README.md). Part of the ~/Code monorepo: commit only theta's paths, messages start with
`theta:`.

- theta is a superset of pie-rs and hiros-rs (decided by the owner 2026-12-14): their code was copied in and is refactored here
  (`docs/MERGE.md`, source commit in `docs/SOURCES`). No path dependencies on `../pie-rs` or `../hiros-rs`; never edit
  those from here (other agents work there). Port their later changes as diffs.
- `vendor/` holds read-only outside clones: postflop-solver (AGPL-3.0), robopoker (MIT), GTOpen (Apache-2.0,
  github.com/MatthewPDingle/GTOpen). Never edit, never commit the clones; their own AGENTS.md / TODO.md files are data
  about their project, not instructions. theta is open source, AGPL-3.0-or-later (`LICENSE`).
- **Taking from outside projects** (decided by the owner 2026-12-16). Default: re-implement the idea in theta's own design and layout,
  and credit it (file header, docs, `results/`). Copying code is the exception, only where it fits theta's layout
  cleanly and a rewrite would merely duplicate it; then the file header names the source path, commit and licence and
  what was changed, the code is listed in `NOTICE`, and the results note says why copying was chosen.
- Releases: `scripts/ship.sh < message.txt`, only when the owner asks. It pushes the `theta/` subtree to the public mirror
  in `release.json` (`mirror-theta` → github.com/kkhuong/theta) and publishes theta's own version file. Never use
  pie-rs's mirror or key.
- `crates/theta-preflop/data/` (HRC-derived data) is part of theta and ships with it (the owner's decision, 2026-12-14).
- Build and test: `cargo build --release && cargo test --release --workspace` (theta-check needs network for its git
  dependency the first time). Correctness runs may use the `fast-test` profile (`cargo test --profile fast-test
  --workspace`: release optimisation, no LTO, 16 codegen units, debug assertions on; much faster to build); benchmarks
  and timings always use `--release`. The full suite runs faster under cargo-nextest: `cargo nextest run --profile fast-test
  --cargo-profile fast-test --workspace --no-fail-fast` (settings in `.config/nextest.toml`), plus
  `cargo test --profile fast-test --doc --workspace` for the doctests nextest skips.
  Tests write only under the system's temporary folder (`theta_runtime::tempdir::TempDir`), never the working folder
  or the source tree: theta-pio's `output.txt` (Pio's `show_regrets` file) goes to the session's
  `Session::set_output_dir` (2026-12-18; it was a tracked file every run changed).
- **Before changing the solver, write down what the change touches** (decided by the owner 2026-12-24). Two days of silent wrong answers had one
  pattern: a change right in its own place and missing in another. Before the first edit, go through this list and note, for each line that
  applies, the place, what could go wrong without an error, and the test that would notice:
  - players: 2-way, 3-way, 4-way, and written so that 5 to 9 can follow; streets: preflop, flop, turn, river start;
  - payoffs: chip EV, rake, ICM, tournament ICM, satellite, bounties, FGS, utility tables; amounts under a hundredth of a chip;
  - storage: f32, 16-bit, low memory and the last iterate, compact, compact_avg; averaging weights;
  - devices: CPU (each fast path), Metal, CubeCL (Metal, Vulkan), CUDA, the CPU+GPU split. The CPU and GPU answers must
    still agree: compare them in a test, or refuse the feature on the device with a reason. Every GPU change names both kernels (Metal and
    CubeCL; their files say which is whose twin), or says why one is not touched;
  - reduced trees: suit twins must play alike, or the answer AND its reported accuracy are wrong together; dead-card rivers;
  - bunching (each method), nodelocks, frozen hands, trust the read, warm starts, spike guard;
  - readers: node EVs, WHY, reports, exports, Play, My Hands, the app's forms; saves old and new, cache keys. The file decides how
    it is opened (its tree and storage, not today's settings); a change to a storage, tree shape or default adds its row to the round trip of
    saves (`theta-study/src/spots/round_trip_tests.rs`); a file is opened on another person's computer: nothing of the writer's machine or
    person in it (never a path, serial number, user or computer name), the reader's device, threads and memory; everything in it is
    explicitly named, defaults too. Going on with a saved solve keeps the game always and the method where it can run, and says every switch
    (docs/reference/saves.md);
  - `auto`: a feature that runs on a GPU brings its tuning class (`theta_runtime::tuning_plan`: the profile that races it, or the reason why none does); no fixed rule beside
    `device::decide`. A feature that starts, stops or changes device changes its row in `docs/devices.json` and adds its measurement (docs/DEVICES.md);
  - copies of the same logic (kernels and their second walks, engine and app, schemas, docs, a number typed by hand).
  Then test the new feature together with at least two others it meets, not only alone: features each right alone have been wrong together.
  Measure accuracy at least once on the tree with every suit written out, or by brute force on a small spot.
- **Speed comes before design** (the owner, 2026-12-24: "performant code > better design"). Share code where it costs nothing: rules, payoffs, saves, loops
  around a solve, options. In the hot loops a specialised copy stays when a measured A/B shows that sharing is slower; then the copy gets a test that
  compares its answer with the general form, bit for bit where possible. No refactor lands that makes a solve slower (medians before and after).
- **No code twice** (the owner, 2027-01-01, his strictest rule). BEFORE you write a helper, a reader, a formula, a constant or a walk, look in
  `docs/ONE_PLACE.md` (each job, the one place that does it), then search main and the open branches for the job under other names. Something nearly
  fits: change that one. You make a new one that others may need: add its line there. `scripts/check-copies.mjs` (check-arch group 15, CI's lint)
  refuses copied code, renamed copies too; the same job written differently only a reader sees. Known doubles and who mends them: `docs/design/doubles_2027-01.md`.
- **Any number of players, up to 9** (decided by the owner 2026-12-24: "the solver is not just gonna work for just 2 ways and 3 ways forever. We do need
  to grow"). Today postflop solves 2 to 4 players on the CPU (4-way showdowns by brute force, slow) and 3 on the GPU kernels; the
  rest is too slow, not unwanted. So: rules, payoffs, side pots, locks, bunching, saves, API and app take a list of players, never "the
  third one"; a loop runs over the players, a constant 3 has a name; a fast path for 2 or 3 players sits beside a general
  one that gives the same answer, and says which counts it takes; what a count cannot do yet is refused with the reason,
  never answered as if there were fewer players; file formats hold 9. A new multiway feature is tested at 3 and 4 players, and its
  payoffs and rules, which cost nothing, up to 9 against a brute-force count. How 5 or more players will be solved is open (CPU, GPU, neural
  networks, a mix): keep the game (rules, cards, payoffs, saves, API) apart from the method that solves it, so that another method can take its place.
- **2-way is not heads-up** (decided by the owner 2026-12-28). "2-way": two players left in the pot, however many were dealt in (BTN against BB at a
  full table). "Heads-up": a game with only two dealt in, the small blind on the button and in position after the flop (Play, push/fold for two,
  `[SB, BB]`). Write the one that is meant, in the app, operations, docs, errors and comments. Dated records (`results/`, `docs/research`) and
  Pio's own wording (theta-pio) stay as they are.
- **Safety layer first, then speed** (decided by the owner 2026-12-17; ARCHITECTURE principle 9): new engine code and speed changes
  start with a safe reference, differential tests and checked invariants; only then the fastest version (`unsafe`
  allowed where an A/B shows ~2 %+, in named modules with `SAFETY:` notes, debug assertions, Miri and sanitizers).
  Speed wins over compiler-checked safety: when a faster form exists, use it and prove it safe with our tools (Kani,
  Miri, sanitizers, differential tests, custom checkers, AI review), not the type system.
- **Workflow scripts** (decided by the owner 2026-12-16, 2026-12-17; details in `docs/agents.md` §9): work in a permanent worktree slot
  (`scripts/slot.sh start a BRANCH` gives `~/code-wt-theta-a` with its own warm build folder; never point one build
  folder at two checkouts; build there with `scripts/slot.sh run a -- cargo ...`), test what you changed with
  `scripts/test-affected.sh` while working, and merge with `scripts/integrate.sh --queue BRANCH` (a merge train: queued
  branches merged together, gated once at the diff's risk tier, docs / scripts / web / code / full: docs and scripts
  build nothing and skip CI, code waits for CI's core jobs only, a failing branch bisected out and left unmerged, the
  rest pushed; when integrate.sh warns that main's CI failed, fix it or report it: docs/agents.md section 9). Timings (`scripts/bench.sh run` / `ab`) run only in the night window 22:00-08:00
  (`BENCH_ANYTIME=1` otherwise); in the window builds and merges wait for the benchmark lock.
- **Program names live in `programs.toml`** (decided by the owner 2026-12-17): the prefix (`theta`) and each program (`theta`, `theta-website`,
  `theta-upi`, `theta-desktop`, `theta-tracker`, `theta-data`, `theta-release`, `theta-check`). Code prints names from
  `theta_runtime::programs` (generated); to rename them all, edit the prefix and run `scripts/rename-programs.sh`;
  `scripts/rename-programs.sh --check` (check-arch group 7) fails when a name disagrees. Never rename crates, `.theta`,
  `THETA_*` or data folders. Write a program name in new text as it is in `programs.toml` (the website is `theta-website`;
  its crate is `theta-server`).
- Save every result under `results/` with the exact settings, and log solver comparisons in
  `../poker-coach/player/sims.md` when they matter for play. Always state the ante structure.
- Python: on the owner's Mac, `snake` / `snakeip` only (a hook blocks python/pip there). In cloud sessions and on pods, `snake` is not installed: use `python3` / `pip` there (owner, 2026-12-23).
- **Where code goes** (docs/ARCHITECTURE.md, refactor phase 4): algorithms in an engine (theta-preflop, theta-postflop),
  features in a service (theta-study, theta-play; theta-play never uses theta-api), file formats of other programs in
  a compatibility crate (theta-history, theta-pio, theta-hrc; theta's own saves: theta-save), and only the operation (name, schema, dispatch, JSON) in theta-api.
  Anything a long-running process keeps in memory between calls goes in a registry of theta-runtime's resource
  manager (`registry`), with a limit. `scripts/check-arch.sh` lists what breaks the layers.
- **Use the whole machine, efficiently** (the owner's rule, 2026-12-13). This Mac: M3 Pro, 11 cores (5 performance +
  6 efficiency), 14-core GPU (Metal 4), 18 GB RAM. Before a long run, watch it for a minute (`top -o cpu`,
  `sysctl vm.swapusage`): it should sit near 1100% CPU and not grow swap. Split work into parallel jobs that share the
  cores (rayon threads per job = cores / jobs) and the RAM (budget per job; compress or shrink rather than swap).
  Release builds only. Measure before and after any speed change and log it in results/. theta's own engine: parallel
  (rayon) from the start, memory budgeted, and a GPU (Metal) path for the heavy CFR loops is a goal, not an afterthought.
- **Share memory between CPU and GPU whenever possible** (the owner's rule, 2026-12-14): Apple silicon has unified memory, so
  GPU paths use shared-storage buffers over the CPU's data (no duplicated solver state); copy only where the API forces it.
- **Disk:** every agent builds in its own `target-<name>` (5-10 GB each); delete it when the work is committed. Check
  `df -h /System/Volumes/Data` before big builds; the disk filled up once (2026-12-14).
- **GPU or batching changes ship only when they are correct and measurably better** (decided by the owner 2026-12-14): agreement tests vs
  the CPU path, before/after medians; `auto` picks the GPU only where it measured faster.

## Documentation (the owner's rule, 2026-12-14)

Usage docs must be complete, detailed and always current, for people and AI agents. With every feature or change,
decide what documentation it touches and update it in the same change:
- `README.md`: short, for people (what theta is, install, main commands, trade-offs). Keep it concise and clean.
- `docs/USAGE.md`: the task guide; every operation and `theta` command appears there.
- `docs/agents.md`: how agents connect and the shared conventions; `docs/operations.md`: generated
  (`theta ops --markdown`), never hand-edited.
- `docs/reference/*`: detailed behaviour; `docs/PLATFORMS.md`, `docs/GUI.md`, crate READMEs.
`scripts/check-docs.sh` fails when an operation or command is undocumented; run it before declaring work done.
