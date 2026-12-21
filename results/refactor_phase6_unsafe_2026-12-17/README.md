# Refactor phase 6, first part: `unsafe` fenced, the size exception, Miri, portability (2026-12-17)

Phase 6 of [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md) ("Phase 6 additions", priority: check-arch at 0).
Branch `theta-p6-unsafe` (slot b), rebased on main d8ab406+ (theta-hrc merged). Machine: M3 Pro, 18 GB, shared with
four other agents (load 40-180 through the night). Correctness with the `fast-test` profile; timings with `--release`.

## The seven `unsafe` sites

| Site (main) | Count | Outcome |
|---|---|---|
| `theta-postflop/src/fast.rs` | 14 | **Kept unchecked, as a sanctioned exception, moved** to `theta-postflop/src/sweep.rs` (a child module of fast.rs, allowed in check-arch): `showdown_into`, unchanged code, with a `SAFETY` note on every block and a `debug_assert!` on every read. The test-only batch twin (`showdown_batch`, 5 blocks) is safe code now. The bounds-checked `showdown_into` (same bits) cost K72r 2.9 % CPU; Kevin's rule: 2 % or more keeps the unchecked reads. A/B below |
| `theta-server/src/shutdown.rs` | 10 | **Moved** to `theta-runtime/src/os.rs` (`os::on_stop`: SIGINT / SIGTERM / SIGHUP through a pipe and a thread, Windows console events; same messages, same exit codes); theta-server keeps writing the live hands. theta-server drops libc, theta-runtime gains it (Unix) |
| `theta-pio/src/session.rs` | 8 | **Moved** verbatim to `theta-pio/src/os.rs` (memory queries, the cycle counter, `strerror`). Not made safe: Rust's `io::Error` text differs from the C library's `strerror` on Windows, and UPI prints it |
| `theta-runtime/src/sysinfo.rs` | 7 | **Moved** to `theta-runtime/src/os.rs` (`os::platform`: sysctl, Mach, kernel32, `/proc`; `os::process_cpu_seconds`); sysinfo keeps the policy |
| `theta-server/src/system.rs` | 4 | **Removed** (duplicate): Windows memory through `theta_runtime::os::{memory_status, process_working_set}` |
| `theta-api/src/control.rs` | 2 | **Removed** from theta-api: `between_chunks` / `chunk_done` use `theta_runtime::scoped::ScopedHook` (the scoped-tls pattern for an `FnMut(&A)`), whose one lifetime erasure is tested under Miri. A fully safe control.rs without such a helper is not possible: the hook borrows the live session (`&mut self`) and is reached from the sampling several frames down, so it cannot be `'static` |
| `theta-script/src/lib.rs` | 1 | **Moved** to `theta-script/src/snapshot.rs` (the `Snapshot` self-reference), with a Miri test |

Every block in the new modules has a `// SAFETY:` note. The older allowed modules (arena 35, gpu_rt 37 of which 12
labelled, gpu 7, simd 12, mapped 6) explain theirs in prose without the label: a follow-up.

check-arch: [before](arch_before.txt) 10 (deps 1, unsafe 7, size 2) on faecc40; [after](arch_after.txt) on this
branch before the rebase 2 (deps 1: theta-hrc, size 1: `theta-api/src/nash.rs`); after rebasing on main with theta-hrc,
1 (`nash.rs`, the API audit's). `theta-pio/src/session.rs` is a documented size exception in the script (listed, not
counted).

## Miri (`cargo +nightly miri test`, nightly 2026-12, aarch64-apple-darwin)

| Crate, tests | Run | Ignored under Miri (reason in the attribute) |
|---|---|---|
| theta-runtime `os::`, `scoped::` | 4 pass | 2 (getrusage / sysctl / kernel32; pipe / sigaction / kill) |
| theta-script `snapshot` | 1 pass | 0 |
| theta-pio `os::` | 0 | 3 (all OS calls, asm, strerror) |
| theta-postflop `arena::`, `simd::`, `gpu_rt::` (feature `gpu-rt`), `fast::tests::showdown*` (`sweep.rs`) | 11 pass | 4 (two turn-tree tests: hours under Miri, a new small river-tree test runs the same build and iterates through `sweep.rs`; dlopen) |
| theta-preflop `native::mapped::` | 2 pass (a new heap / byte-view test) | 3 (file mapping, file system) |
| theta-postflop `gpu.rs` (feature `gpu`, Metal) | not run | 4 marked (objc2 / Metal) |

Two findings, neither UB: `simd::f16_rounding` compared two `2f32.powi(-24)`, and
`fast::tests::showdown_keeps_tiny_and_balanced_masses` built its masses with `2f32.powi(-26)`; Miri perturbs `powi` on
purpose (its float non-determinism), so the masses moved and the test's check that the old f32 sweep would be wrong
no longer held. Both tests now use exact constants (the same values natively). Logs: `miri_*.log`.

## fast.rs A/B: bounds-checked vs unchecked showdown sweep

`scripts/bench.sh ab` in a window the coordinator reserved (other slots idle, private lock
`BENCH_LOCK=.bench_lock_slotb`, taken at load 2.55), the two sides alternating. `base` = main's fast.rs (unchecked
`get_unchecked` reads), `new` = the bounds-checked version (`card[c & 63]`, `theirs[j]`, `as_chunks_mut::<2>()`
for the W / upto pairs, iterators). Same compiler, same commit otherwise; `pf_perf` release builds. No ante (postflop
cases: the pot is dead money at the root).

| Case | Reps | base wall (median) | new wall | Δ wall | base CPU | new CPU | Δ CPU | Answers |
|---|---|---|---|---|---|---|---|---|
| turn (turn_srp) | 21 | 0.300 s | 0.300 s | +0.0 % | 2.89 s | 2.99 s | +3.5 % | identical (8c44dc13) |
| k72r (flop_srp20, 11 threads) | 3 | 124.49 s | 132.78 s | **+6.7 %** | 1157.4 s | 1190.8 s | **+2.9 %** | identical (3b976c2f) |

k72r per repeat (wall / CPU): base 121.70 / 1160.6, 124.49 / 1157.4, 131.05 / 1153.1; new 123.30 / 1190.8,
137.32 / 1192.5, 132.78 / 1183.0. The CPU time is higher in every repeat of `new` (the wall clock is noisier). Turn CPU
medians from `ab/ab_turn/*/summary.tsv`. Raw: `ab/`.

Decision (Kevin's rule, 2026-12-17: unchecked stays if it is 2 % or more faster on K72r): keep the unchecked reads,
fenced in `sweep.rs`. A middle ground (lengths asserted once, iterators so LLVM drops the checks) was what `new`
already was for the card and W / upto reads; the remaining checks (`same[h]`, `out[h]`, `reach_o[...]`, `theirs[j]`)
cannot be dropped that way, so it was not tried separately.

`sweep.rs`'s bounds checks run in every test run: the `fast-test` profile now has `debug-assertions = true`
(Cargo.toml; release, benchmarks and shipped builds unchanged). Suite time with and without it: see "Gates".

## Portability

`scripts/cross-check.sh` (cargo check, release, the whole workspace): see `cross_check.txt`.

## Gates

- Full suite (nextest, fast-test), run twice on this branch:
  - debug assertions ON (the new profile): 1138 run, **1138 passed**, 14 skipped, 600 s (`nextest_debug_assertions_on.txt`);
  - debug assertions OFF (`CARGO_PROFILE_FAST_TEST_DEBUG_ASSERTIONS=false`): 1137 passed and 1 failed, 1312 s. The failure
    is a timing test, theta-cli `tune quick_profile_within_budget_and_invalid_files_are_measured_again`:
    `theta tune --quick` took 30.5 s against its 30 s limit (about 15 s on a quiet machine). It is load-sensitive and
    passed in the ON run.
- Every golden (API, CLI, UPI byte for byte, formats, ranges) passes with debug assertions on: nothing changes
  behaviour under them.
- **Suite cost of debug assertions:** none measurable here. The ON run was the faster of the two because machine load
  differed between the runs (other slots' work); a clean comparison needs a quiet machine.
- Doctests (fast-test): rc 0, 16 crates, none failed (no crate has a runnable doctest).
- `scripts/slot.sh verify b`: the test binaries name only this checkout.
- theta-check river_polar, river_srp, turn_srp: 3 PASS (`theta_check.log`).
- check-docs: every operation and command documented.
- Cross-check: all 7 targets pass, 0 warnings (`cross_check.txt`).
