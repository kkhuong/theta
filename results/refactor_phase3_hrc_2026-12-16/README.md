# Refactor phase 3, HRC part: theta-save / theta-hrc (2026-12-16)

The HRC half of phase 3 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md): the HRC compatibility crate
`theta-hrc` (layer 2 of [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)), split out of `theta-save`, which stays
theta's own save format. Branch `theta-p3-hrc` on main 909b398 (phase 2 merged), rebased on b11efb0 (theta-pio, the 3-way kernel,
GTOpen batch, DE-ICM window and phase 4 merged); slot d (`~/code-wt-theta-d`). In parallel: the phase 4 services and an FGS / ICM speed stream. Machine: M3
Pro (5 P + 6 E cores), 18 GB, shared with those agents. Correctness with the `fast-test` profile; timings with
`--release`.

## The split

theta-hrc depends on theta-save; theta-save does not depend on theta-hrc. Code moved, not changed: function bodies
are the same statements (methods of `Save` that read HRC's files became functions of theta-hrc taking the `Save`,
`self` -> `save`), so the same bits.

| Item (was theta-save) | Now | Why |
|---|---|---|
| `Save`, `SavedNode`, `Body`, `DecisionData`, `EndData` | theta-save (crate root) | the save model; `.theta` stores it |
| `encode_action` / `decode_action`, `node_data_len` | theta-save (crate root, public) | both containers write actions and node data this way |
| `Save::of_solver`, `tree`, `equities`, `is_complete`, `first_street` | theta-save | the engine's solver into the model and plain reads of it |
| `native` (`.theta`: `write_theta`, `read_theta`, `write_theta_file`, `Index`, `Options`, `Precision`, `is_theta*`, `wants_theta`) | theta-save `native` | theta's own format; the file's format name `"theta-save"` is unchanged |
| `native::convert`, `settings_text_of_file`, `settings_of_file` | theta-hrc `files` | they read `.hrcz` (the zip) and write it |
| `Save::read` / `read_file` (either format), `write_file` (by extension), `write` (`.hrcz`) | theta-hrc `files`, `format`; as methods through `theta_hrc::HrcSave` | reading or writing `.hrcz` |
| `format` (`.hrcz` / `.hrcv` zip, records, Gson's NaN) | theta-hrc `format` | HRC's container |
| `settings` (`settings.json`) | theta-hrc `settings` | HRC's description of a hand |
| `Save::solver` | theta-hrc (`HrcSave::solver`) | it interprets HRC's settings (`settings::hand_of`, `subtree_of`) |
| `viewer` (`Viewer`, `Save::viewer`) | theta-hrc `viewer` | HRC's viewer save and `idx.dat`; a `.theta` through theta-save's `Index` |
| `edit` (Add Postflop Strategy Data, Change Postflop Abstraction) | theta-hrc `edit` (methods through `HrcSave`) | HRC's commands |
| theta-library `data_dirs`, `data_file` (`structures.json`, `htmlexport.template`) | theta-hrc `data` | HRC's data files; theta-library (layer 3) now depends on theta-hrc |
| theta-preflop examples `parse_cases`, `rangetools_cases`, `time_left_cases`; tests `parse_fixtures`, `rangetools_fixtures`, `time_left_fixtures`; `tests/common/time_left.rs`; `tests/data/{parse_cases,rangetools,time_left}.jsonl` | theta-hrc `examples/`, `tests/` | the port's side of `re/harness` and the replays of HRC's recorded answers |

`HrcSave` is one extension trait (`use theta_hrc::HrcSave`) so that a call keeps its form (`Save::read_file(path)`,
`save.solver(..)`); the work is in the modules. Callers import from the owner: no re-export, no shim. theta-api's
files that used `theta_save` (15 sources and a test after phase 4; theta-study, theta-play, theta-history and theta-cli
had none) were changed mechanically by
[migrate_imports.sn](migrate_imports.sn) (`theta_save::settings` -> `theta_hrc::settings` and the like, `use
theta_hrc::HrcSave` where a moved method is called, the `theta-hrc` dependency). It ran on this branch before phase 4
and again on phase 4's files after it merged (the earlier commit dropped), then the compiler checked the rest.

Left where it is, on purpose (recommendations below):

- **HRC mode inside the engines and foundations**: 34 places in theta-preflop (24), theta-cards (8) and theta-payout
  (2) read `theta_runtime::compat`; none in theta-postflop. Listed with what each keeps in
  [hrc_mode_checks.md](hrc_mode_checks.md).
- **The abstraction harness**: theta-preflop's `abstraction_dump` example and `abstraction_fixtures` test share their
  helper (`tests/common/abstraction_dump.rs`: HRC settings to an abstraction configuration) with the engine's own
  `mc_fixtures`; theta-library's `lib_cases` (theta-library is above theta-hrc) and theta-script's `script_tree`.
- **theta-script** (HRC's tree-script API on QuickJS) and **theta-library** (HRC's structure and range libraries,
  exports, Java number formats): their own crates.

## Gates

| Gate | Result |
|---|---|
| Full suite | `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast --test-threads 3` on the final branch (on b11efb0, after phase 4): **1,126 passed, 0 failed, 14 skipped** ([nextest.log](nextest.log)); before phase 4, on the split: 1,110 / 0 / 14. Doctests (`cargo test --profile fast-test --doc --workspace`): pass ([doctests.log](doctests.log)). (The first run, before the split, had one failure: `golden_api`'s `gui_misc_args`, tracker_import's SQL date bound following the wall clock past midnight UTC; phase 4's 5585acf pins that clock. It passed in this run.) |
| `.hrcz` round trips | `golden_formats` (theta-api: `.hrcz` written by `nash`, HRC's own `.hrcz` / `.hrcv` read, `.hrcz -> .theta -> .hrcz` byte-identical, resave): pass, not re-recorded; theta-hrc's `native` (`hrcz_to_theta_to_hrcz_is_identical`, `convert`, `settings_of_file`) and `viewer`: pass |
| HRC fixtures / HRC mode | the suite runs in HRC mode (`.cargo/config.toml`): theta-hrc's `hrc_file` (files written by HRC's save code) and the moved replays `parse_fixtures`, `rangetools_fixtures`, `time_left_fixtures`, and every `*_fixtures` / `*_hrc` test of theta-preflop, theta-library, theta-script, theta-api: pass |
| Goldens | golden_api, golden_cli, golden_formats, golden_ranges, theta-pio `golden`: pass, none re-recorded |
| theta-check | river_polar, river_srp, turn_srp **PASS** (value diff 0.001 / 0.070 / 0.010 % pot, as in phases 1 and 2) ([theta_check.log](theta_check.log)) |
| check-docs | `scripts/check-docs.sh` (the final branch's `theta`): docs cover every operation and command ([check_docs.txt](check_docs.txt)) |
| check-arch | main b11efb0 **10** -> **9** (deps 1 -> 0: "target crate theta-hrc does not exist yet" gone; on 909b398 it was 20 -> 19); nothing new. theta-save is mapped as itself, layer 1 beside the preflop engine; theta-hrc (2) -> theta-save (1) and theta-library (3) -> theta-hrc (2) point down ([arch_violations_main.txt](arch_violations_main.txt), [arch_violations.txt](arch_violations.txt)) |
| slot verify | `scripts/slot.sh verify d`: the test binaries name only this checkout |
| rustdoc | `cargo doc --no-deps -p theta-save -p theta-hrc -p theta-library`: no warnings |

## Benchmarks: A/B against main

A 6-max 20bb Monte Carlo hand (`results/format_2026-12-14/six20.args.json`: Octopi's 8-max tree script with 6
seats, ante 0.125bb from every player on top of the stack, ChipEV, 3M deals; 42,585 nodes, a 75.2 MB `.hrcz`), the
paths theta-hrc and theta-save carry: `.hrcz -> .theta` (f32 and strategy16), `.theta -> .hrcz`, the whole hand into
a solver from either format, one node through the index ([ab/run.sh](ab/run.sh)). Release builds of main 909b398
and of the split (the save code is the same on every later base), each case a fresh process, base and new
alternating, under the benchmark lock, `THETA_CACHE=off THETA_TUNE=off`, HRC mode off. The machine was not quiet:
main's integration suite ran beside it (1-minute load 24-39), so the runs took the lock without waiting for a quiet
machine (`BENCH_NO_WAIT=1`); two passes, 7 and 15 rounds ([ab/runs_pass1.tsv](ab/runs_pass1.tsv),
[ab/runs_pass2.tsv](ab/runs_pass2.tsv), [ab/pooled.md](ab/pooled.md)):

| case | main wall s | theta-hrc wall s | wall | main CPU s | theta-hrc CPU s | CPU | main footprint MB | theta-hrc footprint MB | footprint | answers |
|---|---|---|---|---|---|---|---|---|---|---|
| conv_theta | 0.130 | 0.130 | +0.0 % | 0.320 | 0.330 | +3.1 % | 269.1 | 270.1 | +0.4 % | same |
| conv_s16 | 0.130 | 0.130 | +0.0 % | 0.335 | 0.330 | -1.5 % | 235.3 | 233.9 | -0.6 % | same |
| conv_hrcz | 0.100 | 0.110 | +10.0 % | 0.130 | 0.130 | +0.0 % | 325.7 | 326.2 | +0.2 % | same |
| load_hrcz | 1.110 | 1.095 | -1.4 % | 1.215 | 1.210 | -0.4 % | 998.4 | 992.8 | -0.6 % | same |
| load_theta | 0.920 | 1.020 | +10.9 % | 1.260 | 1.270 | +0.8 % | 995.6 | 994.0 | -0.2 % | same |
| node_hrcz | 0.000 | 0.000 | 0 | 0.000 | 0.000 | 0 | 2.7 | 2.7 | +0.0 % | same |
| node_theta | 0.010 | 0.010 | +0.0 % | 0.000 | 0.000 | 0 | 15.9 | 16.0 | +0.6 % | same |

**Answers identical** in every case and repeat (the written files byte for byte, the loads' output). **CPU time and
memory equal** (CPU within -1.5 / +3.1 %, the +3.1 % one 10 ms tick of 0.32 s; footprint within 1 %). Wall time
under that load is noise: the same case moved by up to 15 % between passes in either direction (load_hrcz +6 % in
pass 1, -1 % pooled; load_theta +8 % then +1 %, +11 % pooled), single runs spread 0.7-2.2 s, and per round the new
build was faster in about half of the pairs; the short converts move by one 10 ms clock tick. No regression.

## Decisions, with a recommendation each

1. **Where theta's own preflop save lives.** Now: crate theta-save, layer 1 beside theta-preflop (check-arch maps it
   so). ARCHITECTURE gives theta-postflop its own saves inside that engine and says nothing of the preflop engine's.
   *Recommendation:* keep theta-save as its own crate. Merging it into theta-preflop would put zstd and a file format
   into the engine for one feature, and theta-postflop's save already uses the same container (same magic and
   header, flag 1 = postflop; `theta_postflop::save`), so a shared container in theta-save is the natural next step.
   Add a theta-save row to ARCHITECTURE's table (layer 1, "theta's own save files").
2. **ARCHITECTURE's theta-hrc row** says "`.hrcz` read/write, HRC-exact behaviour (`THETA_COMPAT=hrc`), HRC data
   loading". *Recommendation:* "`.hrcz` / `.hrcv` and HRC's `settings.json`, conversion to and from theta's saves,
   HRC's data files, the port's side of the HRC comparisons; HRC-exact behaviour inside the engines is an engine
   option (`theta_runtime::compat`), not this crate." Keep the process-wide mode: the checks that change results
   (equity tables, rake of an uncalled bet, the MTT ICM method, runouts) sit deep in hot or shared code where an
   explicit option would touch every caller, and the mode is set once per process (server `--compat`,
   `.cargo/config.toml` for tests). Revisit only if HRC mode and fixed mode ever have to run in one process.
3. **theta-script**: check-arch maps it to theta-hrc, ARCHITECTURE lists it under interfaces ("batch scripts").
   *Recommendation:* keep it a crate of its own in layer 2 (HRC's tree-script API; theta-api builds trees with it),
   and fix both: ARCHITECTURE's interfaces row drops it and the compatibility layer names it; check-arch maps it as
   itself. Merging it into theta-hrc would make every user of `.hrcz` build QuickJS (a C build).
4. **theta-library**: check-arch maps it to theta-study; it is almost all HRC's library and export file formats
   (structures, saved ranges, HTML / CSV exports, Gson / Java number formats). *Recommendation:* fold it into
   theta-study as planned (the study features are its users), its HRC file formats kept in their own modules; it now
   reads HRC's data files through `theta_hrc::data`. Only a product question if the owner wants HRC's libraries
   (structure manager, saved ranges) dropped rather than kept.
5. **The harness pieces left behind** (`abstraction_dump`, `lib_cases`, `script_tree`). *Recommendation:* leave
   them; `abstraction_dump` can move once the engine's `mc_fixtures` stops sharing its helper (a test-only change).

No external change (CLI, API JSON, file formats): none needed or made.
