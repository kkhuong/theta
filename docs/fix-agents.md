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
  from `/Users/kkhuong/Code/pie-rs`, never `git add` them. Stage `pie-rs/` files by name only.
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

## HRC's bugs: the compatibility switch

HRC mode is an explicit option of each calculation (refactor phase 6, `results/refactor_phase6_hrc_option_2026-12-17`): the
engines and foundations take a `theta_runtime::compat::Compat` from their caller (the hand's `HandSetup::compat`,
a field of the solver or table that came from it, or an argument such as `parse_range(text, compat)`) and never
read the process-wide mode; `scripts/check-arch.sh` (rule 6) fails if they do. Fixed behaviour by default, HRC's
behaviour exactly in `Compat::Hrc`. The edges (programs, server, theta-api, services, compatibility crates, tests)
turn the process-wide mode into that value: `compat::mode()`, HRC mode when `THETA_COMPAT=hrc` (or after
`compat::set(Compat::Hrc)`). The comparison scripts and `run_all.sh` set HRC mode, and `.cargo/config.toml` sets it
for `cargo test`, because most tests compare with recorded HRC results. So when you fix one of HRC's bugs:
- keep HRC's code path exactly as it is under `if setup.compat.is_hrc() { .. }` (or whatever `Compat` reaches
  that code), and put the fix in the other branch; the comparisons and existing tests must still pass unchanged;
  if the code has no `Compat` yet, thread it in from the caller, never read `compat::mode()` in an engine;
- test the fixed behaviour in a test of its own that runs both modes on the same input, each with its own
  explicit mode (`HandSetup::new(..).with_compat(Compat::Fixed)`; see
  `crates/theta-preflop/tests/compat_one_process.rs`);
- move the item in README from "HRC bugs reproduced on purpose" to a section "HRC bugs fixed"
  (create it after that list if it is not there yet), saying what HRC does, what the port does
  now, and that HRC mode keeps HRC's behaviour.
