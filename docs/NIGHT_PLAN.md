# Night of 2026-12-14 (03:15–10:00): theta to a working version

Kevin's goal: theta works for preflop, postflop, ChipEV + ICM + FGS; best of pie-rs (HRC) and hiros-rs (Pio);
hardware-optimised; builds and runs on macOS, Linux, other Unix, Windows; correct (tested); usable through CLI, GUI,
MCP (AI agents are the main users). README with notes, trade-offs, assumptions.

## Workstreams and file ownership (agents running in parallel must not edit each other's files)

| Stream | Owner | Files it may edit | Goal |
|---|---|---|---|
| W1 postflop engine | agent `engine` | `crates/theta-postflop/**`, `crates/theta-check/**`, `results/engine_*` | faster than postflop-solver on the K72r benchmark, exact agreement kept (theta-check, tests); memory budget, compression; public API kept or only extended |
| W2 one interface | agent `api` | `crates/theta-api/**`, `crates/theta-cli/**`, `crates/theta-server/**`, `crates/theta-upi/**` | postflop operations (spot solve, strategy/EV queries, node lock, UPI pass-through) in the JSON API, so CLI, MCP, HTTP all get them; `theta` CLI subcommands |
| W3 platforms | agent `platform` | `.github/**`, `scripts/**`, `docs/PLATFORMS.md`, cfg-only fixes in crates not owned above (theta-core, theta-library, theta-save, theta-script, theta-data, theta-update, theta-desktop, theta-tracker) | `cargo check` for x86_64/aarch64 Linux, Windows (msvc/gnu), macOS x86_64/arm64; Linux build + full tests in Docker; problems in W1/W2 files are reported, not fixed |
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
