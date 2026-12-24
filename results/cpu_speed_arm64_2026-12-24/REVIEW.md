# Independent review of theta-cpu-speed-arm64 (2026-12-24)

Reviewed: 0d76faa5 (engine code dc77882f) on the reviewed 67bbcbfaa, by an agent that did not write it.

**Verdict: pending.** Nothing wrong found so far. Still to run: GitHub's arm64 Linux, macOS and Windows arm64 runners (after the merge train), and the merge of main.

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
- **Memory:** a second set of 3-way buffers (eight lanes) per thread on arm64, about 2 MB, not in any estimate. On x86 (four lanes, 4 threads) the phases raise a 3-way turn's peak from 30 to 37 MB, with ICM from 33 to 42 MB.

## Bit identity

Base 2359bb3fa, phases on, phases off. `examples/phase_grid.rs` is new: a fixed grid of flop texture x stack depth x street x storage, the model and the suit reduction rotating over it.

| run (x86-64) | same | different | skipped |
|---|---|---|---|
| grid, 2-way: 640 cases, one thread | 640 | 0 | 0 |
| grid, 3-way: 320 cases, one thread | 320 | 0 | 0 |
| grid, phases on, four threads, against the base on one | 960 | 0 | 0 |
| grid with `theta-cpu-micro` (8cca0598) merged in, x86-64-v3, phases on, one thread | 960 | 0 | 0 |
| `phase_bits` seeds 30001-30600 | 547 | 0 | 53 (over 10 s) |

The author's 800 seeds on arm64 Linux were checked in the logs of that run: 800 same, none skipped.

**Covered by the grid:** rainbow high and dry, rainbow connected, two-tone high, two-tone low, monotone, paired, trips, broadway. 2-way 0.5, 2, 4.5 and 12 pots behind; 3-way 5, 60 and 97.5 bb for everyone and two uneven
sets (12 / 30 / 9 and 45 / 20 / 30 bb) with a 9 bb pot. Rivers, turns, flops. 2-way f32, 16-bit, compact, low memory; 3-way f32, 16-bit. Chip EV, rake, ICM, nodelocks (part of the hands, and one that leaves lines without reach),
bunching weights; full and reduced suit trees. No ante is modelled: the pot is dead money.

**Not covered:** every combination of these (each cell meets one or two models); wide ranges on flops (the grid's are narrow there, as are those of `phase_bits`); nodelocks in 16-bit and compact storage 2-way, which the engine refuses.

## Tests

- Full CPU workspace suite (fast-test): 1,757 of 1,758 passed, 33 ignored. The other, `api_golden_0`, needs the `sqlite3` program, which the machine lacked; it passes with it. Doctests pass.
- Miri, x86-64 and arm64: `batches`, regret matching, the f16 rounding, the unchecked showdown sweep, the no-reach scan pass. The lane tests did not finish in 25 minutes and were not run to the end.
- Clippy: no warning the base does not have. `check-arch --strict`: 0 violations. `check-docs`, `path-scan`: pass. rustfmt: the new files and the lane files are clean; `simd.rs`, `kernel.rs` and the other old engine files were not clean
  before this branch and wait for the planned clean-up.

## The timing claims

- All 100 rows of the four t6 tables were recomputed from `raw/`: every median, quartile, range and count matches. So do the ranges claimed: iterations 0.45-0.93, checks 0.38-0.83 of the base's time.
- **Noise of the M1, not said before:** checks of the base against its own copy (t1) gave medians of 0.96-1.02 on one thread and 0.90-1.28 on three. The gains are larger than that.
- **One stack depth per kind of spot.** `cpu_speed` now takes `BOARD@X` (X pots behind). A first look on x86 (shared 4-vCPU VM, portable build, 4 threads, 3 rounds, `raw/review_x86_quick.jsonl`): 2-way turns at 0.5, 1.5, 4 and 8 pots
  0.68-0.79, checks 0.67-0.80; 3-way turns at 1 and 4 pots 0.66-0.71, checks 0.46-0.49.

- **M3 Pro** (the Mac session's run at 901ad62bf): recomputed from the 819 raw rows; its figures are right (README, "Owed on the Mac"). It meets the rule for turning the phases on.
- **The CPU speed paper** (`apple.tex` on `theta-cpu-speed-paper`, f7187c859): every cell of its table stands. Two additions: its noise figures are of iterations only (checks on the M1: 96-102 % on one thread, 90-128 % on three), and
  the M3 Pro run is now there.

## Default and wording

- `kernel::PHASES_DEFAULT` is on everywhere but on Apple silicon, as intended; the crate README, `docs/PLATFORMS.md` and `docs/reference/multiway.md` say so, and `tests/river_phases.rs` checks it.
- "Heads-up" for a pot with two players is now "2-way" in this branch's write-up.
