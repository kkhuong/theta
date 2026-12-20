# Refactor phase 0: the safety net and the baseline (2026-12-15/16)

Phase 0 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md): everything users and agents see is pinned,
speed and memory are measured, and today's architecture violations are listed, so phases 1-6 can prove they
changed nothing. **No production code was changed**: the binaries measured here are origin/main b09eefc (tests,
scripts and docs added on top of it).

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS 26.5, shared with other agents. Release builds (fat LTO),
`CARGO_TARGET_DIR=target-p0`.

## What was added

| Piece | Where | Run |
|---|---|---|
| API goldens: all 72 operations of `theta ops`, 49 cases, 279 calls | `crates/theta-api/tests/golden_api.rs`, `tests/golden/cases/`, `expected/` | `cargo test --release -p theta-api --test golden_api` (~37 s) |
| CLI goldens: 68 cases (every subcommand's help, solves, ops, models, tune, upi, call, play) | `crates/theta-cli/tests/golden_cli.rs`, `tests/golden/` | `cargo test --release -p theta-cli --test golden_cli` (~1-2 s) |
| File formats: `.cfr`, `.hrcz` / `.hrcv`, model files v1 / v2, HRC library files; `.theta` round trip only | `crates/theta-api/tests/golden_formats.rs`, `tests/golden/formats.json`, `files/` | `cargo test --release -p theta-api --test golden_formats` (~1 s) |
| Benchmarks: one entry point, compare mode | `scripts/bench.sh` (+ `bench_util.py`) | `scripts/bench.sh run BIN OUT`, `scripts/bench.sh compare results/refactor_baseline_2026-12-16 OUT` |
| Soak test (memory of one long-running process) | `crates/theta-api/tests/soak.rs`, `scripts/soak.sh` | `scripts/soak.sh OUT_DIR` (ignored in the normal suite) |
| Architecture check, report-only | `scripts/check-arch.sh` | `scripts/check-arch.sh [--strict] [--out FILE]` |

How to run, what is masked and when re-recording is allowed: [docs/agents.md](../../docs/agents.md), "Golden tests
and the refactor safety net". Every golden passed on the unchanged code three times in a row (twice directly,
once in the full suite under `cargo test`).

## Golden cases by area (API)

| Area | Cases | Calls |
|---|---|---|
| preflop (nash push/fold HU, 3-way ICM with BB ante, FGS depth 1, simple tree, Monte Carlo, rare lines, tree_preview with caller_extra / seat_sizes, preflop_memory) | 8 | 14 |
| preflop tools (range, equity, icm, eval, sizing_notation, fgs_depth, mtt_stacks, bubble factors / export) | 7 | 29 |
| saved hands (.hrcz: load, convert, subtree_from, hand_histories, pio_export, line_stats, line_stats_control, bunching, json_export, hand_config, rename / duplicate, add_postflop_data, change_abstraction; import / review hands) | 11 | 54 |
| postflop (solve, node, lock, locks, resolve, save / load .theta and .cfr, multiway, upi, exploit, trust, why, study, quiz, hand categories, turn cards, report with in_short / why / standard sizes / villain model, best size, report_queue, gtow_range) | 11 | 93 |
| player models (list / get / save v1 and v2 / copy / delete, model_from_vault on a tiny VAULT database, nash with models and raise corrections, preflop_trust, postflop_play_as_model) | 4 | 33 |
| Play (stored session played by policies, review, stateless state, ante presets, tournament with pause / resume) | 3 | 29 |
| libraries, hand histories, tune | 5 | 27 |

## What is masked, and why

- **Wall-clock times** (`seconds`, `*_ms`, `*_seconds`, `elapsed*`, `build_s`, `est_seconds`, `seconds_per_flop`, Play's
  thinking times, the report queue's "Takes about"): they vary run to run.
- **This machine** (`available_memory`, `available_bytes`, the tuning fingerprint, `postflop.split`'s default, the GPU
  block and `why_cpu` of preflop_memory, RAM lines of the text): they differ between machines. The memory limit is not
  masked but fixed (`THETA_MEMORY_MB=4096`), so estimates that report it are pinned.
- **Per-run ids and the clock:** Play session ids, `created` / `updated` of model files, Play's hand and tournament
  numbers and dates (taken from the clock; `scrub_clock`), the stateless Play `state` blob, temporary paths (replaced by
  `{TMP}`, `{ENV}`, `{FIX}`, `{DATA}`).
- **Timing-dependent answers:** a line_stats sampling stopped by line_stats_control records only its state and node;
  a running report's progress.
- **Rounding:** every number to 9 significant digits. Large arrays / objects / strings are a length, a hash and samples.
- Thread-dependent Monte Carlo is avoided rather than masked: `THETA_THREADS=4` everywhere and `threads: 1` with a fixed
  seed for the Monte Carlo cases.

## Baseline (benchmarks)

`scripts/bench.sh run target-p0/release results/refactor_baseline_2026-12-16 --reps 3`, then the long cases
(`--only play100,fgs_ft8nl_3,fgs_ft9_3`) and `mc6_det` (`--only mc6_det`) in later windows (`meta.txt` has one block
per run). Medians of 3 fresh processes under the shared benchmark lock;
`THETA_CACHE=off THETA_TUNE=off`; preflop tables from a filled table cache (mapped) except `tables_cold`.
**Ante structure:** postflop cases have no ante (the pot is dead money at the root); preflop cases post a 1bb BB ante
first, from the stack (`bb_ante_first`), no other ante; Play cases use Play's structures (play_turn / play_river: no
ante, blinds 100/200; play100: `live`, a 1bb BB ante before the blind, from the stack). Every fingerprint below is
stable over the 3 repeats except mc6, the multi-threaded Monte Carlo timing case (recorded, never compared); its
repeatable twin `mc6_det` (the same spot on one thread with seed 7, 2M deals) is the Monte Carlo answer check. play100
is repeatable once Play's `ms` and `created` fields are left out of the fingerprint (fixed before its rows were taken); the FGS checksums equal those
of `results/memory2_2026-12-15` (e.g. ft9 depth 2: 1.967572570637e5).

| case | n | wall s | CPU s | peak RSS MB | footprint MB | fingerprint | stable |
|---|---|---|---|---|---|---|---|
| k72r | 3 | 111.210 | 1132.66 | 4652.0 | 4653.6 | 3b976c2fcce0e77c | yes |
| turn | 3 | 0.280 | 2.86 | 37.2 | 36.3 | 8c44dc1313a9a18c | yes |
| river | 3 | 0.000 | 0.00 | 2.7 | 1.8 | 7b9553a5f173c758 | yes |
| river2k | 3 | 0.120 | 0.12 | 2.7 | 1.8 | 9cc2ce90ade7931d | yes |
| report | 3 | 68.020 | 547.16 | 1132.1 | 1079.4 | d073ab9253983e1b | yes |
| play_turn | 3 | 1.100 | 10.93 | 63.7 | 62.8 | 25eb77450c5a94c0 | yes |
| play_river | 3 | 0.040 | 0.04 | 2.7 | 1.8 | da3007b9c6cfffaa | yes |
| save | 3 | 0.280 | 2.37 | 147.8 | 141.6 | 8f832d1fc49bdf89 | yes |
| conc_turn4 | 3 | 1.329 | 9.84 | 105.1 | 101.2 | 8c44dc1313a9a18c | yes |
| treebuild | 3 | 0.160 | 0.15 | 200.4 | 199.9 | 348bcefe5b2be4a7 | yes |
| tables_cold | 3 | 0.300 | 0.47 | 337.5 | 251.3 | 2.957626244447e-7 | yes |
| tables_warm | 3 | 0.030 | 0.02 | 179.9 | 2.0 | 2.957626244447e-7 | yes |
| fgs_ft6_1 | 3 | 0.060 | 0.36 | 190.4 | 12.5 | 4.445141683296e4 | yes |
| fgs_ft9_1 | 3 | 0.410 | 4.02 | 215.0 | 37.0 | 1.967543808026e5 | yes |
| fgs_ft8nl_1 | 3 | 0.210 | 1.94 | 203.2 | 25.3 | 1.292504737135e5 | yes |
| fgs_ft6ko_1 | 3 | 0.050 | 0.36 | 190.5 | 12.6 | 5.193803920846e4 | yes |
| fgs_ft6_2 | 3 | 0.520 | 5.22 | 193.7 | 15.8 | 4.445171693548e4 | yes |
| fgs_ft9_2 | 3 | 15.160 | 156.11 | 237.5 | 59.5 | 1.967572570637e5 | yes |
| fgs_ft8nl_2 | 3 | 5.830 | 58.21 | 214.8 | 36.8 | 1.292525810176e5 | yes |
| fgs_ft6ko_2 | 3 | 0.590 | 5.69 | 193.8 | 15.9 | 5.193837091575e4 | yes |
| fgs_ft6_3 | 3 | 9.310 | 95.96 | 224.9 | 47.0 | 4.445174885859e4 | yes |
| fgs_ft6ko_3 | 3 | 10.170 | 104.14 | 226.9 | 49.0 | 5.193839128102e4 | yes |
| mtt150 | 3 | 0.050 | 0.29 | 208.5 | 30.4 | 2.635973527160e6 | yes |
| mtt1000 | 3 | 0.170 | 1.43 | 210.6 | 32.6 | 4.072039503427e5 | yes |
| nash6 | 3 | 1.540 | 8.78 | 125.5 | 36.7 | 1a82beadd319c8f4 | yes |
| mc6 | 3 | 6.120 | 63.09 | 10.2 | 6.1 | 0f37b9e27a680d7d,bfe19e773eb9708f,dae519db31b939a5 | NO |
| conc_fgs4 | 3 | 70.168 | 555.41 | 853.7 | 130.9 | 1.967572570637e5 | yes |
| conc_nash6_4 | 3 | 4.144 | 28.86 | 494.8 | 139.2 | 1a82beadd319c8f4 | yes |
| fgs_ft9_3 | 3 | 723.860 | 6961.54 | 1126.3 | 748.7 | 1.967588098170e5 | yes |
| fgs_ft8nl_3 | 3 | 221.890 | 2227.94 | 501.8 | 316.7 | 1.292535972424e5 | yes |
| play100 | 3 | 0.100 | 0.09 | 7.7 | 4.2 | 8cbc942bf1caf611 | yes |
| mc6_det | 3 | 3.090 | 3.05 | 8.8 | 4.6 | 9216b87716810406 | yes |

Notes: `river` runs in about 5 ms (the wall clock's resolution is 10 ms) and `play_river` in 40 ms: compare their
fingerprints, and their time only through `river2k`. The tiny cases' memory (river 2.7 MB) is near the noise of
`compare`'s 2 % limit. Load rose from 1.7 at the start to about 9 at the end of the first window, and to 14-16 during the long FGS
depth-3 cases (other agents' builds; ft9_3 ran 669-750 s and its peak RSS 859-1148 MB): compare those two with care,
and run `compare` in a quiet window. The soak test's last minute overlapped the first ft8nl_3 repeat (217 s against
222 s for the other two; the median is unaffected).

## Soak test ("before")

`soak/` (300 rounds, `THETA_THREADS=4`): every round a small postflop solve that is never closed (a river, or every
other round a turn); every 5th a Play hand in a new stored session and a line_stats sampling under a new session name;
every 10th a VAULT model built and saved and a flop report of a new spot.

```
soak: 300 rounds in 189 s (THETA_THREADS=4)
rss after round 1: 16.7 MB
rss after round 50 (reference: every kind of work has run, one-time loads in): 518.5 MB
rss after round 300: 640.2 MB (+121.8 MB over the reference, 0.49 MB per round; +623.5 MB over round 1)
peak rss: 640.2 MB
open postflop solves at the end: 300
rss after postflop_close all: 570.6 MB (+52.1 MB against the reference)
verdict: GROWS: memory stays above the reference (unbounded registries; phase 4 must bring it back)
```

The curve (`soak/soak_rss.csv`): one-time loads come with the first Play / line_stats / report rounds (round 1 16.7 MB, round 50 518 MB); after that memory keeps rising with the open solves, the report cache, Play sessions and line_stats sessions, and `postflop_close all` gives back only part of it (+52 MB stays above the reference). RSS swings by about 100 MB between rounds (allocator), so phase 4 should compare the after-close number with the reference, and run the soak twice.

Phase 4 must make memory return to the reference (`SOAK_MAX_GROWTH_MB` set in its gate).

## Architecture checklist

`arch_violations.txt` (`scripts/check-arch.sh --out ...`): **55 violations** — dependency direction / structure 14,
duplicated foundation concepts 20, algorithms in theta-api 9, `unsafe` outside the allowed modules 9, files over 3,000
lines 3. Judgement calls in the crate-to-layer mapping are in the script's header (theta-core judged as theta-preflop;
theta-save and theta-script as theta-hrc; theta-library as theta-study; theta-postflop's `fast.rs` counts as an unsafe
violation because ARCHITECTURE.md allows only the arena, SIMD and GPU modules).

## Full suite

`cargo test --release --workspace --no-fail-fast` with the new tests: 118 test binaries, 1099 passed, 1 failed,
13 ignored (the soak test is one of the ignored). The failure was golden_formats: `cargo test` sets `THETA_COMPAT=hrc`
(`.cargo/config.toml`) and that test did not clear it (golden_api and golden_cli do), so HRC mode wrote a different
`.hrcz` and structures file. Fixed (f5cb3fd); golden_formats then passed twice under `cargo test`, so the suite stands
at 1100 passed, 0 failed (golden_api and golden_cli passed in the suite run as well). `scripts/check-docs.sh target-p0/release/theta`: docs cover every
operation and command.

## Findings while pinning

- Reading a theta-written `.cfr` and saving it again does not give the same bytes (the 16-bit strategies are
  re-quantised; first difference at byte 14916 of 51288). Pinned as it is (`cfr.read_write.*`).
- A `.hrcz` written by HRC goes through `.theta` and back to a different file (zip settings differ from HRC's; the hand
  read back is identical); one written by theta comes back byte for byte. Pinned.
- `bench.sh`'s answer fingerprint first missed Play's `ms` and `created` fields (play100 unstable); fixed before the
  play100 baseline was taken.
