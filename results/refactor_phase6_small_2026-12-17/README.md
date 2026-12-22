# Refactor phase 6: the smaller items (2026-12-17)

Branch `theta-p6-small` (slot d), from main 48bd282. The "smaller items found on the way" of
[docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md) ("Phase 6 additions"), one commit each. Machine: M3 Pro
(5P + 6E cores, 18 GB), shared with other agents' builds and test runs all along (load 15-90 most of the session).
Ante: none in any spot here (postflop spots: the pot is dead money at the root; the tune workloads are those of
docs/USAGE.md "Auto-tuning", whose Monte Carlo one posts 0.125 bb from every stack).

| # | item | state |
|---|---|---|
| 1 | Pio helpers out of theta-cards into theta-pio | done |
| 2 | 3-way time / memory estimate recalibrated | done (CPU / wall estimate 2.4-6.3x too high -> 0.86-1.22x) |
| 3 | resource limits in `theta tune` | done (quick under load ~19: 17-18 s -> 10-13 s) |
| 4 | `bench.sh` takes its lock first | done |
| 5 | the two 3-way scratch structs merged | done |
| 6 | the ~34 MB of the Pio walks' footprint | explained and fixed (-45 MB on K72r) |
| 7 | ARCHITECTURE wording for theta-save, theta-hrc, theta-script | done |
| 8 | tests remove their temporary folders | done |

## 1. Pio's helpers move to theta-pio

What theta-cards held that only theta-pio used, or that is Pio's convention (code moved, the same bits):

- `iso::board` (Pio's suit classes of a postflop board: `iso_profile`, `suit_iso` with its f32 scale, the dealt-card
  swaps `dealt_card` / `scatter_range` / `scatter_lock_bytes`, ported from Pio's binary) -> `theta_pio::iso`;
- `equity` (`equity_vs`: `calc_eq`'s order, f32, Pio's flop doubling of the weight line) -> `theta_pio::equity`
  (theta's EQ in `postflop_node` already came through `theta_pio::eq_node_rows`);
- `cards::parse_board_pio` (Pio's `set_board` token) -> `theta_pio::board`;
- the `iso_agree` test (Pio's board classes against HRC's canonical forms) -> `crates/theta-pio/tests/`.

Not moved: `combo_range` (the Pio / hiros-rs range syntax is theta's own combo-range syntax, used by the engine,
the library and theta-api) and `categories::pio_combos` (the name is Pio's, but the order is theta's own 1326
order). check-arch's "suit isomorphism" ownership check skips `theta-pio/src/iso.rs` (Pio's convention, not a
second theta implementation). Tests: theta-cards + theta-pio 384 passed; check-arch 0.

## 2. The 3-way estimate, recalibrated

`postflop_solve_multiway` `estimate_only` against measured solves of the eight standard spots
(`results/refactor_phase2_2026-12-16/3way/inputs`; [estimate3/run.sh](estimate3/run.sh), release build, every core,
2 processes each, under the benchmark lock after a quiet wait; load during the runs 16.5-17.5 with ours ~11, so
other work held ~6 cores). Measured CPU per iteration = the solver's `cpu_seconds` / (iterations x (1 + 2 /
check_every)), as the estimate counts each exploitability check as two iterations.

| spot | est / measured CPU before | after | `est_seconds` / wall before | after |
|---|---|---|---|---|
| river_srp3 (chip EV) | 2.37 | 0.92 | 3.3 | 1.02 |
| river_srp3_icm | 3.45 | 0.86 | 4.3 | 0.86 |
| river_srp3_pko | 3.48 | 0.86 | 4.3 | 0.86 |
| river_srp3_16bit | 2.45 | 0.95 | 3.3 | 1.02 |
| river_limp4 (4-way) | 5.44 | 1.01 | 6.3 | 0.93 |
| turn_srp3 | 2.74 | 1.06 | 3.4 | 1.04 |
| turn_srp3_icm | 4.72 | 1.22 | 5.7 | 1.19 |
| flop_srp3_small | 3.00 | 1.16 | 3.6 | 1.12 |

Changes (`theta-postflop` `multiway::solver`, theta-api `postflop::multiway`): `UNIT_SECONDS` 7.5e-9 -> 2.9e-9;
the 3-way ICM / bounty terminal terms (semi-separable and folded traverser) x 0.5 on top; the 4-way chip-EV terms
x 0.48; the wall model divides by 0.75 x cores (was 0.6) above 1e6 work units (was 5e6: the river spots run on
every core too). The memory estimate was right and is unchanged: `memory_mb_compressed` equals the solver's
`memory_mb` on every spot (0.8, 0.3, 25.0, 27.6, 475.7 MB); the process footprint adds about 12 MB (tables, code).
The `postflop_multiway` golden is re-recorded for the estimate fields only (`est_cpu_seconds_per_iteration`
0.00096707625 -> 0.00037393615 and the `est_model` text; `est_seconds` is masked): the deliberate re-record the
2026-12-16 kernel stream asked for (results/multiway_kernel_2026-12-16, decision 1). Files: `estimate3/before/`
(runs.tsv, measured.tsv, the old estimates), `estimate3/after/` (the new estimates of the same inputs).

## 3. Resource limits in `theta tune`

The quick profile timed out at 30 s in the suite under load (`theta-cli` test `tune`). Now
(`crates/theta-api/src/tune.rs`, docs/USAGE.md "Auto-tuning", "Resource limits"):

- At the start the calibration reads the 1-minute load average (new `theta_runtime::sysinfo::load_average`,
  `getloadavg` in `os.rs`), the memory available and theta's memory limit. **Busy** = other work keeps half the
  cores or more busy (`THETA_TUNE_BUSY=1/0` forces it).
- Busy: the time limit is the profile's budget (15 s quick) instead of 1.5x; the quick profile repeats twice and
  halves its Monte Carlo deals and turn iterations; the one-thread speeds run once once the time is used up.
- Always: a knob whose runs would pass the time limit (warm-up time x candidates x repeats) is not started and keeps
  its default, with a note (the first knob is always measured); a workload over the calibration's memory room (the
  smaller of theta's memory limit and half of what is available; postflop turn, 3-way, GPU classes) is skipped.
- `THETA_TUNE_THREADS=N` caps the thread counts tried.
- The tuning file records `machine` (load at start and end, busy, memory, the time limit); `theta tune --show`
  prints the limits in force (`limits`).

Measured (fast-test builds, `theta tune --quick --no-save`, alternately, load ~19 on 11 cores; [tune/](tune/)):
before 18.1 / 17.2 s, after 13.3 / 10.2 s (busy detected, limit 15 s, every thread knob still measured). The test
now accepts a later knob skipped for time, with its note, and checks `machine` and `limits`; it passed under load
(12.6 s). Times measured on a busy machine are noisy (before picked 5 threads for icm / postflop in one run): the
docs say to run `theta tune` again on a quiet machine.

## 4. `bench.sh`: the lock first

`take_lock` takes the lock (atomic `mkdir`) before anything else, then waits, holding it, for a quiet machine (no
rustc / cargo, load under 3). Two runners can no longer both see a quiet machine and start together. Also: a lock
whose `bench.sh` owner died is removed after 30 s; `BENCH_QUIET_MAX=SECONDS` gives up (exit 3, lock released)
instead of timing on a busy machine; `bench.sh lock [--quiet] -- CMD` holds the lock around a build or a script
(nested `run` / `ab` reuse it). Checked by hand: nested reuse, stale-lock removal, the give-up path.

## 5. One 3-way scratch struct

`multiway::showdown`'s `Scratch` (`two_way`) and `SweepScratch` (`heads_up`, `sweep_u`) had the same reach vectors and
dead rows twice per thread; they are one `Scratch` in one thread-local (each user resets the rows it fills and
zeroes the vectors it wrote, as before; the functions never nest). Same arithmetic; the multiway tests and golden
pass. Per thread about 2 x 10.6 KB + 13.6 KB less (one pair of 1326-f64 vectors and one dead-row table).

## 6. The Pio walks' footprint: the missing ~34 MB

Phase 3 measured +48 MiB footprint on the K72r v4_small run (`tools/upi-harness/scripts/flop_srp.upi`) and
explained 14 MiB (the per-decision slot table). **Cause of the rest:** each slot was a `std::sync::Mutex`, and on
macOS std's `Mutex` is a pthread mutex boxed lazily: the first `lock()` allocates a 64-byte block
([lock_probe.rs](pio_memory/lock_probe.rs): 1,000 fresh mutexes locked once = 1,000 blocks, 64,000 bytes; an
`RwLock` = 0). The walks lock every decision's slot, so every decision paid 24 + 64 bytes. K72r has 699,829
decisions: 64 B x 699,829 = 42.7 MiB, less the PioNode that shrank by its `incentives` field (64 -> 48 B size class,
-10.7 MiB), plus the slots (16.0 MiB): +48 MiB, as measured.

Accounting with a counting allocator ([pio_mem_account.rs](pio_memory/pio_mem_account.rs), live requested bytes after
each command; the same program on 909b398 and on this branch) on a turn version of the script (2,504 decisions;
[accounting_*.tsv](pio_memory/)): after `build_tree` old 14,212,286 B / 18,209 blocks, phase 3 14,372,638 B /
20,714 blocks (+160,352 B = 64.0 B and one block per decision), fixed 14,212,446 B / 18,211 blocks (+160 B). On
K72r (build only): old 3,322,714,620 B, fixed 3,322,714,780 B.

**Fix:** the slots are `RwLock`s taken for writing only (exclusive, the same semantics as the mutex): 24 bytes,
no allocation (std's queue lock on macOS, futex on Linux, SRW on Windows). A/B on K72r (release theta-upi,
20 steps, alternately, 2 each, under the lock; [ab.sh](pio_memory/ab.sh), [ab_runs.tsv](pio_memory/ab_runs.tsv)):
footprint 6405.9 / 6405.6 MB -> 6360.6 / 6359.6 MB (-45.7 MB, -0.71 %), RSS -45 MB; replies byte-identical (EVs,
MES, exploitability). Time: before 98.8 / 104.5 s wall, 757.8 / 760.5 s CPU; after 107.6 / 113.7 s, 773.2 / 781.8 s
(+2.3 % CPU); the before-1 run was the only one at a quiet start (load 2.9; the others 14-19), and the lock is taken
about 28 M times in a run (an uncontended CAS either way, under 0.1 % of 760 s), so this reads as load, not the
change; to be confirmed in phase 6's final benchmark.

## 7. ARCHITECTURE: theta-save, theta-hrc, theta-script

The crate table now has: theta-save (layer 1, theta's Monte Carlo save model and `.theta`, beside the preflop engine;
no dependency on theta-hrc), theta-hrc (layer 2: HRC's files on top of theta-save, `settings.json`, convert, viewer,
edits, `HrcSave`, data files, FGS depth rules, the comparisons; HRC-exact engine behaviour is an engine option, not
this crate) and theta-script (layer 2 beside theta-hrc, as check-arch already mapped it: HRC's JavaScript tree
scripts -> theta-preflop's `CustomRules`; it was listed as an interface, "batch scripts"). theta-tracker joins the
interfaces row.

## 8. Test temporary folders

`theta_runtime::tempdir::TempDir::new(tag)`: `$TMPDIR/theta-test-<tag>-<pid>-<n>`, removed with its contents on
drop, so also when a test panics (unit tests for both). Every test that made a folder or file in `$TMPDIR` by hand
uses it now (about 70 sites in theta-api, theta-server, theta-pio, theta-cli, theta-play, theta-hrc,
theta-preflop, theta-runtime, theta-data; theta-update, which has no dependencies, has a local guard with the same
prefix). Left as they are on purpose: production paths (the live Monte Carlo session's save, theta-server's work
folder), the golden tests' `.got` dumps written on a mismatch for diffing, the soak test's kept results, an
example. Tests that set the process-wide `THETA_PLAY_DIR` take turns (a mutex) so each has its own folder.
integrate.sh's prune stays as a backstop (it also matches `theta-test-*`); docs/agents.md says how tests make
temporary folders.

## Goldens changed

- `postflop_multiway` (item 2): `est_cpu_seconds_per_iteration` and `est_model` only.
- `tune` (API) and `tune_show` (CLI) (item 3): `tune --show` has a new `limits` field / "limits now:" line with this
  machine's load and memory, masked in both goldens (the expected files gain the masked field / line).

No other golden changed; UPI output and `.cfr` unchanged (theta-pio's golden passes).

## Gates (branch head, slot d)

- Full suite: `cargo nextest run --profile fast-test --cargo-profile fast-test --workspace --no-fail-fast`: 1153 run,
  1151 passed, 14 skipped; the 2 failures were the tune goldens (the new `limits` field), fixed by the masking commit
  and re-run: golden_api and golden_cli pass.
- Doctests (`cargo test --profile fast-test --doc --workspace`): pass (none fail; 1 ignored).
- theta-check river_polar river_srp turn_srp: PASS (value diffs 0.001 / 0.070 / 0.010 % pot).
- `scripts/check-docs.sh`: docs cover every operation and command.
- `scripts/check-arch.sh --strict`: 0 violations.
- `scripts/slot.sh verify d`: the test binaries name only this checkout.
