# Independent review of theta-cpu-speed-arm64 (2026-12-24)

Reviewed: 0d76faa5 (engine code dc77882f) on the reviewed 67bbcbfaa, by an agent that did not write it.

Reviewed with it: `theta-cpu-speed-arm64-on` 33cfc0d3 (the phases on by default on Apple silicon), merged here.

**Verdict: READY, both branches as one** (this branch holds both). No wrong answer found; one finding fixed (the tuning file). The owner's decision on the Mac default is recorded in the commit ad9784eb and the README.

## Found and fixed

| finding | fix | test |
|---|---|---|
| **The tuning file kept the old walk's CPU / GPU crossovers.** Its fingerprint had the machine, theta's version and the GPU build, not the CPU walk. A machine tuned on the same version would go on choosing the GPU where the faster CPU now wins, on any platform whose default changes. | `cpu_walk` in the fingerprint: this build's default, not `THETA_RIVER_PHASES`, so a single run with the variable does not discard the file | `a_file_measured_with_another_cpu_walk_is_not_used` (theta-cli) |

It notices a changed default, not a faster kernel under the same default: on x86-64, tuned since the first stage, run `theta tune` once.

## The code

No wrong answer found; no solver code changed by the review. Read: every changed kernel and its caller against `multiway/showdown.rs`, `sweep.rs` and `fast.rs`.

- **No `unsafe`, no intrinsics, no fused multiply-add** in this branch or in the stage it is built on.
- **Products kept per class** (`two_way`, `sweep_u`): the same factors as before at every read; each is updated where the combo changes class and zeroed after the sweep. `both` stays stale between calls, but only entries
  of hands live in this call are read, and those are written first.
- **Signed zeros:** a hand without reach used to give `payoff x 0`, which is -0.0 for a negative payoff, and now gives +0.0. It cannot show: `snapped` turns either zero into +0.0 at the end, and no other sum changes by it.
- **Order of additions:** unchanged in every kernel. `folded_showdown` and `semi` work a term out once instead of for every row entry, with the same operations.
- **Batches:** more than four jobs always means six to eight, so the lane count and the buffer agree. `lanes_to` checks that its rows are apart. Spare lanes repeat the last job and are not copied out.
- **x86-64** keeps four lanes and the old batches.
- **Memory:** a second set of 3-way buffers (eight lanes) per thread on arm64, about 2 MB, not in any estimate. Peak of a 3-way turn, 4 threads, phases off and on: arm64 Linux 31 and 44 MB, ICM 34 and 47 MB; x86 30 and 37 MB, 33 and 42 MB. A 2-way turn: 16 and 17 MB. About 3 MB per thread, fixed, whatever the tree.

## Bit identity

Base 2359bb3fa, phases on, phases off. `examples/phase_grid.rs` is new: a fixed grid of flop texture x stack depth x street x storage, the model and the suit reduction rotating over it.

| run (x86-64) | same | different | skipped |
|---|---|---|---|
| grid, 2-way: 640 cases, one thread | 640 | 0 | 0 |
| grid, 3-way: 320 cases, one thread | 320 | 0 | 0 |
| grid, phases on, four threads, against the base on one | 960 | 0 | 0 |
| grid with `theta-cpu-micro` (8cca0598) merged in, x86-64-v3, phases on, one thread | 960 | 0 | 0 |
| `phase_bits` seeds 30001-30600 | 547 | 0 | 53 (over 10 s) |

**Native arm64 Linux, on the merge with main** (GitHub run 51558282565; base: main 6b9cdc1f1 node by node):

| run | same | different | skipped |
|---|---|---|---|
| grid, 2-way and 3-way, one thread, phases on and off | 960 | 0 | 0 |
| grid, phases on, four threads | 960 | 0 | 0 |
| `phase_bits` seeds 40001-40400 | 381 | 0 | 19 (over 20 s) |

arm64 and x86-64 give the same 960 fingerprints, main's are those of 2359bb3fa, and all are in `raw/review_grid_*.txt` for the next comparison.

The author's 800 seeds on arm64 Linux were checked in the logs of that run: 800 same, none skipped.

**Covered by the grid:** rainbow high and dry, rainbow connected, two-tone high, two-tone low, monotone, paired, trips, broadway. 2-way 0.5, 2, 4.5 and 12 pots behind; 3-way 5, 60 and 97.5 bb for everyone and two uneven
sets (12 / 30 / 9 and 45 / 20 / 30 bb) with a 9 bb pot. Rivers, turns, flops. 2-way f32, 16-bit, compact, low memory; 3-way f32, 16-bit. Chip EV, rake, ICM, nodelocks (part of the hands, and one that leaves lines without reach),
bunching weights; full and reduced suit trees. No ante is modelled: the pot is dead money.

**Not covered:** every combination of these (each cell meets one or two models); wide ranges on flops (the grid's are narrow there, as are those of `phase_bits`); nodelocks in 16-bit and compact storage 2-way, which the engine refuses.

## Tests

- **On the merge with main (6b9cdc1f1): the full CPU workspace suite, 1,804 of 1,804 passed**, 34 skipped (x86-64). `check-docs` and `check-arch --strict` pass on it.
- **Native arm64 on that merge** (GitHub run 51558282565, `review-arm.yml`): Linux and macOS (M1), all of theta-postflop, with the phases on and off (283 tests each time); Windows (`aarch64-pc-windows-msvc`), build, library tests and `river_phases`. All passed.

- **With `theta-cpu-speed-arm64-on` merged in** (238532f15): theta-postflop, theta-cli `tune`, theta-api `golden_api` and `multiway_correctness`, 320 of 320 passed (x86-64); type check for `aarch64-apple-darwin`, tests included, no warnings.
- **Trial merge with the next train** (`theta-merge-train-20261224b` 76b15c1d3, which holds `theta-cpu-micro`, dead-card rivers by default and the 3-way suit twins): the same suites, 356 of 356 passed; the grid, that train against the merge
  with the phases on and off, 960 of 960 the same. One conflict, `docs/PLATFORMS.md`, resolved as in the README's merge notes.
- Before the merge, the full CPU workspace suite (fast-test): 1,757 of 1,758 passed, 33 ignored. The other, `api_golden_0`, needs the `sqlite3` program, which the machine lacked; it passes with it. Doctests pass.
- Miri, x86-64 and arm64: `batches`, regret matching, the f16 rounding, the unchecked showdown sweep, the no-reach scan pass. The lane tests did not finish in 25 minutes and were not run to the end.
- Clippy: no warning the base does not have. `check-arch --strict`: 0 violations. `check-docs`, `path-scan`: pass. rustfmt: the new files and the lane files are clean; `simd.rs`, `kernel.rs` and the other old engine files were not clean
  before this branch and wait for the planned clean-up.

## The timing claims

- All 100 rows of the four t6 tables were recomputed from `raw/`: every median, quartile, range and count matches. So do the ranges claimed: iterations 0.45-0.93, checks 0.38-0.83 of the base's time.
- **Noise of the M1, not said before:** checks of the base against its own copy (t1) gave medians of 0.96-1.02 on one thread and 0.90-1.28 on three. The gains are larger than that.
- **Stack depth.** The author's runs had one depth per kind of spot. `cpu_speed` now takes `BOARD@X` (X pots behind). Native arm64 Linux (Neoverse N2, release builds, 16-bit, 1 and 4 threads, 5 rounds, turns on a rainbow, a two-tone, a
  monotone and a paired flop, `raw/review_linux_depth.jsonl`), phases on against the base, lowest-highest median over the flops and threads; faster in all 960 comparisons:

  | pots behind | 2-way: iterations | checks | 3-way chip EV: iterations | checks | 3-way ICM: iterations | checks |
  |---|---|---|---|---|---|---|
  | 0.5 | 0.76-0.79 | 0.82-0.86 | 0.68-0.77 | 0.54-0.58 | 0.84-0.93 | 0.68-0.72 |
  | 1.5 | 0.71-0.75 | 0.78-0.80 | 0.60-0.68 | 0.47-0.49 | 0.62-0.68 | 0.53-0.56 |
  | 4 | 0.69-0.73 | 0.73-0.75 | 0.53-0.59 | 0.43-0.45 | 0.53-0.56 | 0.44-0.46 |
  | 8 | 0.67-0.71 | 0.72-0.75 | 0.52-0.58 | 0.42-0.45 | 0.51-0.57 | 0.43-0.47 |

  Short stacks gain less (small trees, small batches); the flop texture makes little difference. Not covered: depths on flops and rivers, and on Apple silicon. x86 (shared VM, 3 rounds, `raw/review_x86_quick.jsonl`) shows the same direction.
- **M3 Pro** (the Mac session's run at 901ad62bf): recomputed from the 819 raw rows; its figures are right (README, "M3 Pro"). It meets the rule for turning the phases on.
- **The CPU speed paper** (`apple.tex` on `theta-cpu-speed-paper`, f7187c859): every cell of its table stands. Two additions: its noise figures are of iterations only (checks on the M1: 96-102 % on one thread, 90-128 % on three), and
  the M3 Pro run is now there.

## Default and wording

- `kernel::PHASES_DEFAULT` is on everywhere. On Apple silicon by the owner's decision of 2026-12-24 after the M3 Pro run: one constant, its test, comments and docs. x86-64, Linux and Windows compile the same code as before that change.
- What could keep the old choice on a Mac: a tuning file (stale by itself now, `cpu_walk`; the costs learned from solves beside it too) and `THETA_RIVER_PHASES=0`. The time estimate follows the tuning file.
- "Heads-up" for a pot with two players is now "2-way" in this branch's write-up.

## Unchecked

- The memory estimate of 3-way solves does not count the phases' buffers (about 3 MB per thread, 35 MB on 11 cores).
- Metal and the CPU / GPU crossovers of `auto` with the faster CPU: `theta tune` measures them again on arm64; on x86 only when asked.
- Speed on Apple silicon at other stack depths than the spots' own; speed on Windows arm64; wide 3-way flops.
- The lane tests under Miri (safe code; they did not finish in 25 minutes). Kani was not run: no `unsafe` changed.
- On macOS the whole solves of the grid were not run; the M3 Pro's timed runs and `river_phases` give the same bits.
- The time of the ICM kernels on x86 together with `theta-cpu-micro`.
