# Faster integration (2026-12-16)

Kevin approved four changes to how theta work is built, tested and merged (items 2, 3, 4, 6 of the list in the
conversation): no LTO in the `fast-test` profile, permanent worktree slots (`scripts/slot.sh`), testing only changed
crates during a phase (`scripts/test-affected.sh`) and one merge command (`scripts/integrate.sh`). Docs:
`docs/agents.md` §9, `CLAUDE.md`.

## fast-test without LTO

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS 26.5, shared with the refactor phase 2 agent (load averages during
the second measurement 12-19). sccache off for theta's crates (`RUSTC_WRAPPER=`), registry crates already built.

| build of theta's workspace crates and their 125 test binaries | profile | time |
|---|---|---|
| after phase 1's merge (main 76871b5, `cargo clean -p` every theta crate) | fast-test, `lto = "thin"` | 26 min 12 s |
| main 7e1be49, `scripts/slot.sh clean main`, `cargo nextest run --no-run` | fast-test, `lto = "off"` | 2 min 37 s |

About 10x faster to build. Answers unchanged: the full suite under the new profile passed 1,100 of 1,100 (14
skipped) with every golden test (they compare to 9 significant digits) and the doctests
(`scripts/integrate.sh --gates-only`, 2026-12-16 10:12). Test time 563 s against 421 s with thin LTO, measured while
the phase 2 agent was compiling, so part of that is load; the per-test cost of no LTO is still to be measured on a
quiet machine. Benchmarks and timings keep the release profile (fat LTO).

## Stale paths (why slots)

Moving a build folder from a worktree to the main checkout left `env!("CARGO_MANIFEST_DIR")` pointing at the removed
worktree in theta-update's tests and the golden test binaries (cargo does not rebuild workspace crates when only the
checkout path changes): 5 theta-update tests failed. `scripts/slot.sh` gives each line of work a fixed path and its
own build folder; `scripts/slot.sh verify SLOT` checks the current test binaries (33 s, 8 in parallel) and
`integrate.sh` runs it.
