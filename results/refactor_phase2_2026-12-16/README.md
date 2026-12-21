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
| crate `theta-multiway` (tree, solver, showdown, payoff, bunching, save) | `theta_postflop::multiway` | the engine's 3-player mode; node bodies, action and child lists in a `NodeArena`, regrets and strategy sums as arena `Row`s (an f32 decision's two rows side by side), 16-bit headers in the node arena, one scratch allocation per walk step instead of one per player and vector (`multiway::scratch`); the hand-end valuation injected (`payoff::EndValue`) |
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
56-byte heap block per decision only in compressed trees: left as it is (decision for the owner below).

## The 3-way comparison

Recorded on 055da91 before any change (`3way/run.sh`, release, `THETA_CACHE=off THETA_TUNE=off`, every core), then
on this branch. Spots: `results/multiway_2026-12-14` inputs with a fixed iteration count, no early stop
(`target_exploitability` 0) and per-hand EVs (`3way/inputs/`; no ante: the pot is dead money at the flop).
`3way/compare.sn` compares every number of the two answers but the timing and memory fields.

**Answers: identical.** Every number of every spot's answer (EVs, best-response gains, per-hand EVs, strategies,
the convergence log's gains) is the same bit for bit before and after, on all ten spots, in each of the three
repeats of the final window ([3way/compare.md](3way/compare.md)); so is every multiway test and the
`postflop_multiway` golden case (memory fields aside, below). The arithmetic of the walks was kept in the same
order on purpose, so the "within tolerance" gate holds with tolerance 0.

**Time and memory** (final window, 13:45-13:55: 055da91 and this branch alternately, 3 processes each, medians;
[3way/ab_pooled.md](3way/ab_pooled.md), raw times in [3way/ab/](3way/ab/)):

| spot | 055da91 CPU s | phase 2 CPU s | CPU | wall | 055da91 footprint MB | phase 2 footprint MB | footprint |
|---|---|---|---|---|---|---|---|
| river_srp3 (200 it) | 8.3 | 8.4 | +1.3 % | +2.2 % | 12.0 | 12.3 | +2.6 % |
| river_srp3_icm | 9.3 | 9.4 | +1.3 % | +2.9 % | 17.4 | 17.6 | +0.9 % |
| river_srp3_pko | 9.1 | 9.2 | +1.1 % | +1.0 % | 18.0 | 17.6 | -2.5 % |
| river_srp3_16bit | 10.1 | 10.2 | +1.3 % | +3.8 % | 11.8 | 11.8 | -0.4 % |
| river_srp3_pcfr | 11.0 | 10.9 | -0.6 % | -5.7 % | 12.5 | 12.5 | +0.5 % |
| river_srp3_mccfr | 7.4 | 7.4 | -0.7 % | -1.3 % | 11.7 | 11.5 | -1.6 % |
| river_limp4 (4 players) | 164.8 | 165.2 | +0.2 % | -0.1 % | 11.5 | 11.4 | -0.3 % |
| turn_srp3 (100 it) | 178.9 | 180.4 | +0.8 % | -0.2 % | 46.5 | 42.3 | **-8.9 %** |
| turn_srp3_icm (50 it) | 227.7 | 229.0 | +0.6 % | +4.1 % | 64.1 | 57.8 | **-9.7 %** |
| flop_srp3_small (4 it) | 82.8 | 82.0 | -0.9 % | +4.8 % | 707.9 | 527.5 | **-25.5 %** |

So the 3-player mode is **as fast (CPU within +-1.3 %, wall within the window's noise) and smaller**: the node
layout (`Node` 88 -> 24 bytes, bodies and lists in the node arena, no per-node vectors) saves a quarter of a flop
solve's memory and 9-10 % on turns; the river trees are too small to show it (+0.3 MB on river_srp3, the node
arena's first chunk). It is **not faster**: 87 % of a turn solve's samples are the showdown kernel
(`Terminal::fast`), which had to stay as it was for bit-identical answers (decision 3 below). Two things were tried
and measured on the way: a per-thread scratch-vector pool (<= 1 % less CPU, +2-3 MB on the rivers: dropped) and the
strategy sums in an arena of their own (MCCFR's sampled walks 7 % slower: an f32 decision's two rows now sit side by
side). The GPU path does not apply to the 3-player mode yet (the Metal kernel is the heads-up DCFR loop; the 3-way
showdown evaluators have no GPU version).

Earlier windows of the same comparison, with the intermediate builds, gave the same answers (identical) and are not
kept separately.

## Gates

| Gate | Result |
|---|---|
| Full suite | `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast`: **1,107 passed, 0 failed, 14 skipped** (124 binaries; phase 1: 1,100 / 0 / 14) ([nextest.log](nextest.log)); `cargo test --profile fast-test --doc --workspace`: 12 binaries, 0 run, 1 ignored (two crates fewer) |
| Goldens | golden_api, golden_cli, golden_formats, golden_ranges, theta-upi `golden`: pass; one re-record (below) |
| 3-way answers | identical bit for bit on all ten standard spots (below) and the multiway tests (`multiway_correctness` 20, `multiway_bunching` 2, `multiway_save` 2, `multiway_variants` 1) |
| Preflop bit-identical | the preflop goldens and the benchmark fingerprints (tables, FGS, MTT, nash6, mc6_det, play100) unchanged (below); realization: three `nash` realization runs identical with timings masked (heads-up with smoothing, 4-handed averaged rounds, leafnet) |
| theta-check | river_polar, river_srp, turn_srp **PASS** (value diff 0.001 / 0.070 / 0.010 % pot, as in phase 1) ([theta_check.log](theta_check.log)) |
| check-docs | `scripts/check-docs.sh`: docs cover every operation and command |
| cross-check | `scripts/cross-check.sh`: all seven targets ok, 0 warnings ([cross_check.txt](cross_check.txt)) |
| check-arch | 32 -> 20, no new violation (below) |

## Benchmarks

**Full run** (`scripts/bench.sh run <release> bench --reps 3`, every case including the long ones, 10:33-11:40
under the benchmark lock; [bench/](bench/summary.md)), compared with the phase-0 baseline
([compare_vs_phase0.txt](compare_vs_phase0.txt)): **no fingerprint changed** (mc6 excepted, never compared). 20
cases are flagged, nearly all for time (k72r +20.6 %, FGS +6 to +29 %, nash6 +15 %), as in phase 1: the baseline
was measured on a quiet machine the night before, and other agents kept the load at 10-180 (swap 5-8 GB) through
the day. Memory flags: the tiny processes' RSS (river, river2k, play_river 2.7 -> 3.0 MB, phase 1's evaluator
table pages, shared and read-only) and conc_turn4 RSS +2.3 % (as in phase 1), all equal in private memory
(footprint: river -5.6 %, conc_turn4 +0.2 %); fgs_ft8nl_3 footprint +16 % and fgs_ft9_3 -17 % against the baseline,
the FGS depth-3 peak moving with thread timing (the preflop engine's code is unchanged: rename and moves only).

**A/B against 055da91** (built the same way, release, `bench.sh run` of each build alternately in one window:
old, new, old, new, 19 cases x 3 repeats, 12:00-12:56; [ab/](ab/pooled.md)). Medians of the 6 processes of each
build; the answers (fingerprints) are the same for every case:

| case | 055da91 | phase 2 | time | footprint |
|---|---|---|---|---|
| k72r | 118.31 s | 119.09 s | +0.7 % | +0.0 % |
| turn | 0.305 | 0.350 | +14.8 % (10 x 2 re-run: +1.7 %) | -0.8 % |
| river2k | 0.120 | 0.120 | 0 | +0.5 % |
| report | 64.99 | 65.07 | +0.1 % | +1.5 % |
| play_turn | 1.090 | 1.105 | +1.4 % (re-run: -1.8 %) | -0.2 % |
| play_river | 0.040 | 0.040 | 0 | +0.9 % |
| save | 0.275 | 0.270 | -1.8 % | -1.9 % |
| conc_turn4 | 1.305 | 1.296 | -0.7 % | 0.0 % |
| treebuild | 0.145 | 0.140 | -3.4 % | 0.0 % |
| tables_warm | 0.030 | 0.020 | -33 % | -0.4 % |
| fgs_ft9_1 | 0.460 | 0.495 | +7.6 % (re-run: -3.2 %) | -2.8 % |
| fgs_ft9_2 | 16.48 | 16.23 | -1.5 % | -1.8 % |
| fgs_ft6_3 | 11.04 | 10.15 | -8.1 % | -0.6 % |
| mtt150 | 0.060 | 0.050 | -17 % (re-run: -17 %) | -0.4 % |
| nash6 | 1.760 | 1.635 | -7.1 % | -0.6 % |
| mc6_det | 3.170 | 3.110 | -1.9 % | -0.5 % |
| play100 | 0.100 | 0.100 | 0 | -0.4 % |
| conc_nash6_4 | 4.742 | 4.642 | -2.1 % | +0.1 % |

The short cases that moved by more than 3 % in the window (turn, play_turn, fgs_ft9_1, plus fgs_ft6_2 and mtt150)
were run again, 10 repeats x 2 rounds each, alternately ([ab/short_pooled.md](ab/short_pooled.md)): turn +1.7 %
(0.300 vs 0.305 s: one 10 ms clock tick), play_turn -1.8 %, fgs_ft9_1 -3.2 %, fgs_ft6_2 -5.6 %, mtt150 -17 % (0.06 vs
0.05 s). **No case is slower beyond the noise; private memory is equal or lower everywhere.** RSS of the preflop
processes is 10-16 % lower in the new build (shared table pages; footprint equal).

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

Source lines (`src/**/*.rs`, tests and examples not counted):

| crate | 055da91 | phase 2 | |
|---|---|---|---|
| theta-api | 35,269 | 35,142 | -885 of solver code moved out, +758 of the 3-player JSON moved in (was theta-multiway `json.rs`) |
| theta-core -> theta-preflop | 27,502 | 29,951 | + theta-realize (1,457) + `play_matrix`, `memory`, `rare`, `mc::live` |
| theta-realize | 1,457 | - | merged |
| theta-postflop | 24,933 | 29,724 | + `multiway` (4,326) + `exploit`, `realize` |
| theta-multiway | 4,833 | - | 4,326 in theta-postflop + 758 in theta-api (+251: `run`, `scratch`, `EndValue`, the arena build) |
| theta-runtime | 1,496 | 1,533 | `process_cpu_seconds` |

`git diff -M --shortstat 055da91` over the sources: theta-api 1,530+ / 1,657-; theta-postflop + theta-multiway
913+ / 955-; theta-preflop + theta-core + theta-realize 1,151+ / 159- (the rename's identifier changes included).

## Golden re-records

One, deliberate: `golden_api` case `postflop_multiway`, the memory fields only (`bytes`, `memory_mb`,
`memory_mb_compressed` of the estimate and `memory_mb` of the solves: 74,212 -> 68,156 bytes on the estimate). They
are computed from the node types' sizes (`multiway::solver::estimate`), which the arena layout changed (`Node` 88 ->
24 bytes). Every answer of the case (EVs, gains, strategies, saves, loads) is unchanged. No other golden changed.

## Decisions for the owner

1. **Stale crate names in pinned operation texts.** Four texts users and agents see still name the old crates,
   because `theta ops` output is pinned (golden_cli `ops_json`, docs/operations.md, `tune.json`): `range`'s
   `ranking` ("theta_core::hands"), the cash-game `caps` ("theta-core's caps semantics"), `postflop_icm`
   ("valued by theta-core"), `postflop_solve_multiway`'s schema ("theta-multiway's JSON
   (crates/theta-multiway/README.md ...)", now docs/reference/multiway.md) and the tuning text "(theta-realize)".
   Updating them is a deliberate text-only change of the operation docs (re-record `ops_json`, `tune.json` and
   regenerate operations.md). Kept for now; say if they should change.
2. **The heads-up engine's last per-decision heap block.** In compressed (16-bit) trees each decision has a
   `Box<Packed>` (row handles and two scales, 56 B + the allocator's header). Moving it into the node arena makes
   every `ActionNode` 8 B larger (also uncompressed trees) and changes `treebuild`'s fingerprint (it prints the node
   sizes), which this phase may not do. Kept; it can go with phase 3's Pio-field move, which reshapes
   `ActionNode` anyway.
3. **3-way speed.** The move made the 3-player mode smaller (flop: -25 % peak footprint) and removed the walks'
   allocations, but its time is the showdown kernel's (`Terminal::fast` is 87 % of a turn solve's samples), which
   is unchanged because the answers had to stay bit-identical. A faster 3-way needs a new kernel (and then
   tolerance-level, not bit-level, agreement) and a Metal path does not apply yet (the GPU kernel is the heads-up
   DCFR loop). Worth a stream of its own?
4. **Hand histories in phase 3.** theta-preflop's `fgs/review.rs` (the FGS review of a hand) reads the hand-history
   types, so moving `history` to theta-history (layer 2) needs the review to move up too (to theta-study or
   theta-history itself).
5. Still open from phase 1: the realization table directory (`~/.cache/theta/realize` on every system).
