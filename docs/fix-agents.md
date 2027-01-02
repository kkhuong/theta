# Brief for agents working on the engine

The project is a Rust reimplementation of HoldemResources Calculator (HRC) 4.1.0, named pie-rs
(programs `pie`, `theta-website`, `theta-desktop`, `theta-release`, `theta-data`, `theta-tracker`; crates
under `crates/pie-*`). Every part was ported by differential testing against HRC's own classes
run headlessly (README "Ground truth harness"; decompiled sources in `re/build` and
`re/decompiled`, `re/build/index.tsv` maps obfuscated names; Java harnesses and `compare_*.py`
scripts in `re/harness`; `re/harness/run_all.sh [regex]` runs the comparisons, about an hour for
all of them). README "Known bugs and differences" lists every known difference and must stay
exact: remove what you close, add what you introduce.

Working rules:
- pie-rs is the `pie-rs/` folder of the ~/Code monorepo (`~/Code/CLAUDE.md`). Work in your own
  worktree of it (`git -C ~/Code worktree add ../code-wt-<task>`, then work in
  `../code-wt-<task>/pie-rs`). Proprietary files (`re/build`, `re/decompiled`,
  `re/decompiled-preflopdata`, `re/extracted`, `re/input`, `re/tools/jdk`, `re/tools/*.jar`,
  `crates/theta-core/data/*` except tracked files) are git-ignored and missing there: symlink them
  from `~/Code/pie-rs`, never `git add` them. Stage `pie-rs/` files by name only.
- Other agents work at the same time; keep edits to shared files small and local, prefer new
  modules.
- `cargo build --release && cargo test --release` must pass before each commit. Commit in steps
  on your worktree branch, messages starting with `pie:` and with no Co-Authored-By or other
  Claude attribution lines. Do not push, and never run `scripts/ship.sh`.
- Before your report, run the comparisons your work can affect with `re/harness/run_all.sh
  '<regex>'` and get "DONE, 0 failed". Rebuild the harness classes first if you changed a harness
  (`rm -rf re/harness/out/*/classes`).
- When running a server for testing, use a free port, a scratch workspace and
  `THETA_NO_UPDATE_CHECK=1`; stop it afterwards. GUI rules: `docs/gui-agents.md`.

## HRC's bugs

Theta has none of them on purpose, and no switch that brings them back. Most tests compare with recorded HRC results. So when you find one of
HRC's bugs here:
- fix it, and test the right behaviour;
- a recorded result of HRC's that holds the bug becomes Theta's own, with the name of the difference beside it (`differs_from_hrc`:
  `theta_runtime::recordings`); what HRC's recording still judges stays HRC's;
- say in `docs/reference/hrc-differences.md`, "HRC bugs fixed", what HRC does and what Theta does.
