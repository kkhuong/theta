# Refactor phase 2: the engines (2026-12-16)

Phase 2 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md): one postflop engine for 2 and 3 players,
theta-core renamed `theta-preflop` with theta-realize merged in, solver code out of theta-api into the engines.
Branch `worktree-agent-afbecfe5b2956c7f0` on main 055da91 (phase 1 merged). Machine: M3 Pro (5 P + 6 E cores),
18 GB, shared with other agents. Correctness with the `fast-test` profile; timings with `--release`.

## What moved where

| From | To | Notes |
|---|---|---|
| crate `theta-core` | crate `theta-preflop` | crate and identifiers only (`theta_core::` -> `theta_preflop::`, `crates/theta-core/data` -> `crates/theta-preflop/data`); hand-history parsing (`history`) stays inside behind its module boundary for phase 3's theta-history (moving it now would be churn: 7,848 lines used by 7 theta-api and 2 theta-library files and 8 of theta-preflop's test files, and theta-preflop's own `fgs/review.rs` reads its hand types, so the split also needs the review to move up a layer (theta-history is layer 2, above the engine)) |
| crate `theta-realize` | `theta_preflop::realize` (+ `realize::leafnet`) | its flop solve (two theta-postflop games per flop) is `theta_postflop::realize::solve_flop_evs`, handed in by theta-api (`nash/realize.rs`) as a `FlopSolver`: no engine depends on the other. Results bit-identical (three `nash` realization runs compared with timings masked) |
| crate `theta-multiway` (tree, solver, showdown, payoff, bunching, save) | `theta_postflop::multiway` | the engine's 3-player mode; node bodies, action and child lists in a `NodeArena`, regrets and strategy sums as arena `Row`s (strategy sums in arenas of their own), 16-bit headers in the node arena, the CFR walk's scratch vectors from a per-thread pool (`multiway::scratch`); the hand-end valuation injected (`payoff::EndValue`) |
| theta-multiway `json.rs` | theta-api `postflop::multiway` | the operation's JSON (parse, report, schema); its solve loop is the engine's `multiway::run` |
| theta-multiway tests and examples | theta-api `tests/multiway_{correctness,bunching,save,variants}.rs`, `examples/multiway_bench_eval.rs` | they build spots from the operation's JSON; the `solve` example is `theta --json call postflop_solve_multiway` |
| theta-multiway `README.md` | `docs/reference/multiway.md` | |
| theta-multiway `json::cpu_seconds` (2 `unsafe`) | `theta_runtime::sysinfo::process_cpu_seconds` | |
| theta-api `play/matrix.rs` (644 lines) | `theta_preflop::play_matrix` | Play's one-street matrix DCFR |
| theta-api `preflop_memory.rs` (149) | `theta_preflop::memory` (prices); the operation in `nash/preview.rs` | |
| theta-api `nash/rare.rs` (213) | `theta_preflop::rare` (maths); the JSON marks in `nash/detail.rs` | |
| theta-api `nash/live/mc.rs` (857) | `theta_preflop::mc::live` (read-back, deal count, undone looks); sessions, channels, files and JSON stay | its two `unsafe` blocks are gone (`LiveHand::read` borrows) |
| theta-api `postflop/exploit.rs` (740) | `theta_postflop::exploit` (exploit view, trust sweep, WHY by kind, least-exploitable fit); operations and JSON stay | |
| left for phase 4 | theta-api `models/corrections.rs`, `models/preflop.rs`, `postflop/model.rs`, `play/exact.rs` | services (theta-study / theta-play) |

The preflop equity tables stay memory-mapped (`theta_preflop::native::mapped`; `tables_cold` / `tables_warm`
benchmarks below).

**Tree node metadata.** The 3-player mode's nodes went from a heap allocation per node and per vector (a boxed
decision, `Vec`s for actions, children, regrets, strategy sums and the 16-bit pair, an 88-byte `Node` with the
chance node inline) to arenas (`Node` 24 bytes, bodies and lists in the node arena, rows in row arenas). The
heads-up engine's nodes were already in arenas (W33); what is left there per node is the compressed mode's
`Box<Packed>` (the two 16-bit rows' handles and scales; the rows themselves are in arenas) and the Pio state
(`Box<PioNode>`, phase 3) and per-combo locks (`Box<NodeLock>`, rare). Moving `Packed` into the node arena makes
`ActionNode` 8 bytes larger (`NodeBox` is a pointer and an owner handle), which changes `treebuild`'s fingerprint
(`pf_mem` prints the node sizes) and every uncompressed tree's metadata by 8 B per decision for a saving of one
56-byte heap block per decision only in compressed trees: left as it is (decision for Kevin below).

## The 3-way comparison

Recorded on 055da91 before any change (`3way/run.sh`, release, `THETA_CACHE=off THETA_TUNE=off`, every core), then
on this branch. Spots: `results/multiway_2026-12-14` inputs with a fixed iteration count, no early stop
(`target_exploitability` 0) and per-hand EVs (`3way/inputs/`; no ante: the pot is dead money at the flop).
`3way/compare.sn` compares every number of the two answers but the timing and memory fields.

TBD_3WAY

## Gates

TBD_GATES

## Benchmarks

TBD_BENCH

## Architecture checklist

`scripts/check-arch.sh`: **32 -> 20** violations ([arch_violations.txt](arch_violations.txt)).

| group | 055da91 | phase 2 | gone |
|---|---|---|---|
| deps | 11 | 6 | theta-multiway -> theta-core, theta-realize -> theta-postflop, "theta-multiway is a second postflop engine", "theta-realize is a separate crate", "target crate theta-preflop does not exist yet" |
| dup | 0 | 0 | |
| api-solver | 9 | 4 | play/matrix.rs, nash/live/mc.rs, postflop/exploit.rs, nash/rare.rs, preflop_memory.rs (left: models/corrections.rs, models/preflop.rs, play/exact.rs, postflop/model.rs, phase 4) |
| unsafe | 9 | 7 | theta-multiway json.rs (moved into theta-runtime sysinfo, already listed), theta-api nash/live/mc.rs (removed) |
| size | 3 | 3 | |

No new violation. `scripts/check-arch.sh`'s crate map: theta-preflop (was theta-core), theta-realize and
theta-multiway entries noted as merged.

## Lines

TBD_LINES

## Golden re-records

One, deliberate: `golden_api` case `postflop_multiway`, the memory fields only (`bytes`, `memory_mb`,
`memory_mb_compressed` of the estimate and `memory_mb` of the solves: 74,212 -> 68,156 bytes on the estimate). They
are computed from the node types' sizes (`multiway::solver::estimate`), which the arena layout changed (`Node` 88 ->
24 bytes). Every answer of the case (EVs, gains, strategies, saves, loads) is unchanged. No other golden changed.

## Decisions for Kevin

TBD_DECISIONS
