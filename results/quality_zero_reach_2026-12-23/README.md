# The zero-reach fix on the quality suite (2026-12-23, branch theta-quality-zero-reach)

Question: does the P0 zero-reach solver fix (theta-zero-reach-fix, bf07f2b; results/b200_stall_2026-12-23 and
results/zero_reach_fix_2026-12-23) change solution quality across the quality suite, and should it merge?

Branch: theta-quality-zero-reach = theta-zero-reach-fix merged with origin/theta-batch-1222e. No conflicts: the fix
branch sits directly on batch-1222e's tip dd592fa, so the merge was a no-op. On top: one new suite spot (below) and
this folder.

## Short answer

- **The stall is fixed in the suite.** The new spot `3bp_co_btn_Ts8c4d_b80_b200` (the b200 stall) runs into its
  1,000-iteration cap at **6.71 %** of the pot without the fix. With the fix it reaches the 0.3 % target at **150
  iterations (0.1999 %)**, the same figure as results/b200_stall_2026-12-23 (0.200 % at 150).
- **Everything else is unchanged within solve noise.** 48 spots: river, turn, preflop, nodelock, 3bp, icm, srp40 and
  srp100, without the 3-way spots. Every spot still reaches its own target. Preflop and 4 of the 6 river spots give
  the same numbers. The other postflop spots stop at the same check, or one check earlier or later. Their exploitability
  at the stop moves both ways, by up to about a third of the target. Game values and root frequencies move by less than
  the remaining exploitability.
- **No slowdown seen**, but the timings were noisy (load 30-50 from other jobs, three solves side by side).
  results/b200_stall measured 5-10 % more time per iteration under lighter load. That figure still needs a quiet A/B.
- Recommendation: merge. Nothing regresses beyond the noise of where a solve happens to stop, and one tree that used
  to never converge now does. A rebaseline of `results/quality_suite/baseline-macos-aarch64.json` belongs with the
  merge: several spots move by more than the suite's strict ANSWER and CONVERGENCE tolerances, which are tighter than
  solve noise (see "Suite compare").

## How it was run

- Two binaries from one target dir (`~/Code/.theta-target-qs-zero`, release profile with
  `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` to build quicker; neither setting changes
  floating-point results, see Cargo.toml), both reading this branch's spots.json:
  - **fix**: this branch (bf07f2b + the new spot).
  - **base**: the same tree with `crates/theta-postflop/src` checked out at dd592fa (batch-1222e, no fix).
    Everything else is identical, so a base/fix difference is the fix alone.
- `run_ab.sn` runs `quality_suite run DIR --only SPOT` once per spot and binary, 3 jobs at a time, each under
  `nice -n 5`, with the suite's fixed settings (4 threads, no cache, no tuning). Not under `bench.sh lock`:
  **every timing here is noisy**. The Mac had load 30-50 from other agents' jobs. `run_ab.sn merge` gathers
  `raw/{base,fix}/summary.json`, and `table_ab.sn` writes `raw/table_ab.md`.
- **base reproduces the committed baseline exactly on every postflop spot** (same exploitability, iterations and
  fingerprints). So for postflop, "fix vs baseline" and "fix vs base" tell the same story. Preflop differs from the
  baseline in both binaries alike (see "Suite compare"), from preflop changes merged since the baseline.
- Skipped: the 4 3-way spots (the 3-way solver is not part of this fix; it has the same class of bug, see
  results/b200_stall_2026-12-23 "Not done").

## The new spot

`3bp_co_btn_Ts8c4d_b80_b200` (group 3bp; added to `gen_spots.sn` and regenerated into spots.json; no other spot
changed): tree_study's 3bp100_co_btn_t84r spot. BTN 3-bets to 8bb and CO calls, 100bb, CO out of position, board
Ts8c4d, pot 17.5bb, 92bb behind, no ante, chip EV, 1bb = 10 chips, the ranges of `3bp_co_btn_Ts8c4d`. The tree is
examples/b200_stall.rs `80,200`: IP's flop bets b80, b200 and all-in. OOP checks the flop, raises to 60 % and has no
flop all-in. IP re-raises all-in only. Turn and river: b75 and all-in, raises all-in. Cap 3. Target 0.3 %, at most
1,000 iterations.

| run | exploitability (% pot) | iterations | solve s (noisy) |
|---|---|---|---|
| base (no fix) | 6.7129 | 1000 (cap) | 175.8 |
| fix | 0.1999 | 150 | 39.0 |

## Per spot (fix vs base; base = committed baseline)

Exploitability is in % of the pot (preflop: chips, the largest player's gain). "answer" uses the suite's ANSWER rule
(a fingerprint number moved by more than 0.005 + 0.2 %): game values in chips, root frequencies 0..1. Full table:
`raw/table_ab.md`.

| spot | group | target | expl baseline | expl base | expl fix | it baseline | it base | it fix | answer fix vs base | s base | s fix |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 3bp_bb_btn_7h6h5c | 3bp | 0.3 | 0.2846 | 0.2846 | 0.2749 | 120.0 | 120.0 | 120.0 | same (max 0.0072) | 33.4 | 36.9 |
| 3bp_bb_btn_Ac9d4h | 3bp | 0.3 | 0.2024 | 0.2024 | 0.2863 | 187.0 | 187.0 | 150.0 | moved (2 numbers, max 0.008518) | 76.5 | 62.8 |
| 3bp_bb_btn_Kh7d2c | 3bp | 0.3 | 0.2037 | 0.2037 | 0.2050 | 187.0 | 187.0 | 187.0 | same (max 0.0046) | 74.0 | 82.8 |
| 3bp_co_btn_9s9d4c | 3bp | 0.3 | 0.1848 | 0.1848 | 0.2785 | 187.0 | 187.0 | 150.0 | same (max 0.016) | 47.0 | 37.9 |
| 3bp_co_btn_QhJh3c | 3bp | 0.3 | 0.2213 | 0.2213 | 0.2684 | 333.0 | 333.0 | 333.0 | moved (2 numbers, max 0.0173) | 77.8 | 81.2 |
| 3bp_co_btn_Ts8c4d | 3bp | 0.3 | 0.2356 | 0.2356 | 0.2169 | 187.0 | 187.0 | 233.0 | moved (2 numbers, max 0.01072) | 78.6 | 94.8 |
| 3bp_co_btn_Ts8c4d_b80_b200 | 3bp | 0.3 | - | 6.7129 | 0.1999 | - | 1000.0 | 150.0 | same (max 0.0032) | 175.8 | 39.0 |
| icm_ft3_river | icm | 0.2 | 0.1950 | 0.1950 | 0.1950 | 96.0 | 96.0 | 96.0 | same (max 3.1e-07) | 0.2 | 0.1 |
| icm_ft9_srp_8h6h5c | icm | 0.5 | 0.4308 | 0.4308 | 0.4311 | 120.0 | 120.0 | 120.0 | same (max 0.00059) | 88.5 | 74.7 |
| icm_ft9_srp_Kh7d2c | icm | 0.5 | 0.4855 | 0.4855 | 0.4327 | 120.0 | 120.0 | 150.0 | same (max 0.0024) | 143.2 | 168.6 |
| mtt_bubble_srp_Kh7d2c | icm | 0.5 | 0.4726 | 0.4726 | 0.4987 | 150.0 | 150.0 | 150.0 | moved (2 numbers, max 0.006071) | 221.2 | 210.3 |
| lock_ip_cbet70_Kh7d2c | nodelock | 0.5 | 0.3510 | 0.3510 | 0.3961 | 283.0 | 283.0 | 233.0 | moved (1 numbers, max 0.05504) | 188.9 | 151.0 |
| lock_ip_cbet_all_T98 | nodelock | 0.5 | 0.4319 | 0.4319 | 0.4308 | 233.0 | 233.0 | 187.0 | same (max 0.0061) | 117.1 | 107.2 |
| lock_oop_never_checkraise_Kh7d2c | nodelock | 0.5 | 0.3810 | 0.3810 | 0.3905 | 187.0 | 187.0 | 187.0 | same (max 0.0004) | 168.2 | 137.2 |
| lock_river_overfold | nodelock | 0.2 | 0.1784 | 0.1784 | 0.1814 | 77.0 | 77.0 | 77.0 | moved (1 numbers, max 0.1619) | 0.1 | 0.1 |
| fgs_depth1_4way | preflop | None | 0.0023 | 0.0010 | 0.0010 | 100.0 | 100.0 | 100.0 | same (max 0) | 1.4 | 1.4 |
| pushfold_3way_icm | preflop | None | 0.0000 | 0.0000 | 0.0000 | 300.0 | 300.0 | 300.0 | same (max 0) | 0.6 | 0.8 |
| pushfold_6max_icm_ft | preflop | None | 0.0000 | 0.0000 | 0.0000 | 300.0 | 300.0 | 300.0 | same (max 0) | 6.9 | 7.2 |
| pushfold_hu_10bb | preflop | None | 0.0000 | 0.0000 | 0.0000 | 300.0 | 300.0 | 300.0 | same (max 0) | 0.1 | 0.1 |
| raise_tree_hu_20bb | preflop | None | 0.0225 | 0.0225 | 0.0225 | 300.0 | 300.0 | 300.0 | same (max 0) | 0.1 | 0.1 |
| river_3bp_Ac9d4hJs3c | river | 0.2 | 0.1534 | 0.1534 | 0.1534 | 96.0 | 96.0 | 96.0 | same (max 0) | 0.2 | 0.1 |
| river_polar_KcQd7h4s2c | river | 0.1 | 0.0926 | 0.0926 | 0.0926 | 383.0 | 383.0 | 383.0 | same (max 0) | 0.2 | 0.1 |
| river_srp100_As8h3dKd2c | river | 0.2 | 0.1613 | 0.1613 | 0.1608 | 120.0 | 120.0 | 120.0 | same (max 0.0035) | 0.2 | 0.1 |
| river_srp100_Kh7d2c5s9h | river | 0.2 | 0.1780 | 0.1780 | 0.1909 | 150.0 | 150.0 | 150.0 | same (max 0.0051) | 0.2 | 0.1 |
| river_srp100_Th9h8c2cAh | river | 0.2 | 0.1666 | 0.1666 | 0.1666 | 120.0 | 120.0 | 120.0 | same (max 0) | 0.2 | 0.2 |
| river_srp40_Kh7d2cTd4s | river | 0.2 | 0.1665 | 0.1665 | 0.1665 | 96.0 | 96.0 | 96.0 | same (max 8.1e-06) | 0.2 | 0.2 |
| bunching_srp_Kh7d2c | srp100 | 0.5 | 0.3674 | 0.3674 | 0.3653 | 187.0 | 187.0 | 187.0 | same (max 0.00067) | 1379.9 | 1450.2 |
| cash_rake_srp_Kh7d2c | srp100 | 0.5 | 0.3757 | 0.3757 | 0.3758 | 187.0 | 187.0 | 187.0 | same (max 0.00099) | 216.4 | 194.6 |
| co_btn100_Ac7d2h | srp100 | 0.5 | 0.3339 | 0.3339 | 0.3382 | 233.0 | 233.0 | 233.0 | same (max 0.00044) | 141.4 | 144.8 |
| co_btn100_Js9s5d | srp100 | 0.5 | 0.4342 | 0.4342 | 0.4386 | 333.0 | 333.0 | 333.0 | same (max 0.00024) | 136.1 | 124.4 |
| co_btn100_Qd6s4h | srp100 | 0.5 | 0.4066 | 0.4066 | 0.4040 | 233.0 | 233.0 | 233.0 | same (max 0.0044) | 142.3 | 154.7 |
| srp100_5s5d4c | srp100 | 0.5 | 0.3463 | 0.3463 | 0.3437 | 233.0 | 233.0 | 233.0 | same (max 0.0012) | 183.3 | 190.4 |
| srp100_8d7c6s | srp100 | 0.5 | 0.4757 | 0.4757 | 0.4729 | 187.0 | 187.0 | 187.0 | same (max 0.00038) | 263.3 | 264.5 |
| srp100_AdKcQh | srp100 | 0.5 | 0.4099 | 0.4099 | 0.4089 | 283.0 | 283.0 | 283.0 | same (max 0.0018) | 229.7 | 294.5 |
| srp100_As8h3d | srp100 | 0.5 | 0.4404 | 0.4404 | 0.4539 | 283.0 | 283.0 | 283.0 | same (max 0.0023) | 398.1 | 417.5 |
| srp100_Jh4h2h | srp100 | 0.5 | 0.4711 | 0.4711 | 0.4798 | 333.0 | 333.0 | 333.0 | same (max 0.0013) | 142.8 | 125.1 |
| srp100_Kh7d2c | srp100 | 0.5 | 0.3838 | 0.3838 | 0.3830 | 187.0 | 187.0 | 187.0 | same (max 0.00029) | 412.0 | 410.8 |
| srp100_Qh6h5c | srp100 | 0.5 | 0.4352 | 0.4352 | 0.4440 | 187.0 | 187.0 | 187.0 | same (max 0.00029) | 144.9 | 144.3 |
| srp100_Th9h8c | srp100 | 0.5 | 0.4926 | 0.4926 | 0.3719 | 333.0 | 333.0 | 383.0 | moved (2 numbers, max 0.0517) | 244.1 | 340.2 |
| srp40_8h6h5c | srp40 | 0.5 | 0.4686 | 0.4686 | 0.4976 | 120.0 | 120.0 | 120.0 | same (max 0.0032) | 157.4 | 156.6 |
| srp40_As5d3c | srp40 | 0.5 | 0.4762 | 0.4762 | 0.4534 | 187.0 | 187.0 | 187.0 | same (max 0.0014) | 331.9 | 333.7 |
| srp40_Kh7d2c | srp40 | 0.5 | 0.4001 | 0.4001 | 0.4033 | 150.0 | 150.0 | 150.0 | same (max 0.00045) | 322.7 | 205.3 |
| srp40_QdTd7c | srp40 | 0.5 | 0.4283 | 0.4283 | 0.4109 | 187.0 | 187.0 | 187.0 | moved (1 numbers, max 0.006608) | 321.7 | 183.4 |
| turn_3bp_Ac9d4hJs | turn | 0.3 | 0.2972 | 0.2972 | 0.2910 | 96.0 | 96.0 | 96.0 | moved (2 numbers, max 0.03035) | 2.8 | 3.8 |
| turn_srp100_As8h3dKd | turn | 0.3 | 0.2482 | 0.2482 | 0.2414 | 150.0 | 150.0 | 150.0 | same (max 0.00074) | 6.0 | 11.4 |
| turn_srp100_Kh7d2c5s | turn | 0.3 | 0.2950 | 0.2950 | 0.2926 | 150.0 | 150.0 | 150.0 | same (max 0.00079) | 12.7 | 11.5 |
| turn_srp100_Qh6h5cQs | turn | 0.3 | 0.2964 | 0.2964 | 0.2941 | 187.0 | 187.0 | 187.0 | same (max 0.0011) | 12.9 | 15.9 |
| turn_srp100_Th9h8c2c | turn | 0.3 | 0.2124 | 0.2124 | 0.2070 | 187.0 | 187.0 | 187.0 | same (max 0.00043) | 14.5 | 8.4 |
| turn_srp40_Kh7d2cTd | turn | 0.3 | 0.2271 | 0.2271 | 0.2272 | 96.0 | 96.0 | 96.0 | same (max 0.0011) | 6.9 | 6.8 |

### Improved

- `3bp_co_btn_Ts8c4d_b80_b200`: 6.71 % at the cap -> 0.20 % at 150 iterations (the stall).
- Fewer iterations to the target: `3bp_bb_btn_Ac9d4h` 187 -> 150, `3bp_co_btn_9s9d4c` 187 -> 150,
  `lock_ip_cbet70_Kh7d2c` 283 -> 233, `lock_ip_cbet_all_T98` 233 -> 187 (nodelocks: the fix's tests are about
  nodelocked lines).
- Lower exploitability at the same iterations, by more than 2 %: `3bp_bb_btn_7h6h5c` 0.285 -> 0.275,
  `3bp_co_btn_Ts8c4d` (233 iterations, 0.236 -> 0.217), `srp100_Th9h8c` (383 iterations, 0.493 -> 0.372),
  `icm_ft9_srp_Kh7d2c` (150 iterations, 0.486 -> 0.433), `srp40_As5d3c` 0.476 -> 0.453, `srp40_QdTd7c`
  0.428 -> 0.411, turns 1-3 % lower.

### Regressed (more iterations or higher exploitability; all still under the target)

- More iterations: `3bp_co_btn_Ts8c4d` 187 -> 233, `icm_ft9_srp_Kh7d2c` 120 -> 150, `srp100_Th9h8c` 333 -> 383.
  Each is one check interval more, and each stopped well under the target (0.217 / 0.3, 0.433 / 0.5, 0.372 / 0.5).
  The base runs had stopped just under it (0.236, 0.486, 0.493).
- Higher exploitability at the same stop: `3bp_bb_btn_Ac9d4h` 0.202 -> 0.286 (and 150 instead of 187 iterations, so
  the fix stopped one check earlier), `3bp_co_btn_9s9d4c` 0.185 -> 0.279 (likewise 150 instead of 187),
  `3bp_co_btn_QhJh3c` 0.221 -> 0.268, `lock_ip_cbet70_Kh7d2c` 0.351 -> 0.396 (233 instead of 283), `srp40_8h6h5c`
  0.469 -> 0.498, `mtt_bubble_srp_Kh7d2c` 0.473 -> 0.499, `river_srp100_Kh7d2c5s9h` 0.178 -> 0.191,
  `srp100_As8h3d` 0.440 -> 0.454, `srp100_Qh6h5c` 0.435 -> 0.444, `lock_river_overfold` 0.178 -> 0.181.
  The suite judges these against the target: every one is under it.

### Unchanged

The 5 preflop spots (identical numbers: the fix is postflop only), river_3bp, river_polar, river_srp100_Th9h8c2cAh,
river_srp40, icm_ft3_river (identical or within 1e-5), and the rest of srp100, co_btn100, srp40 and cash_rake (same
iterations, exploitability within about 2 %, answer within the ANSWER rule). That includes bunching_srp_Kh7d2c
(0.367 -> 0.365 at 187 iterations; 1380 s base and 1450 s fix, noisy).

### Answers that moved

Every move is smaller than the solve's remaining exploitability:

- `lock_river_overfold`: game values 46.02 / 79.98 -> 46.18 / 79.82 chips (pot 126: 0.13 % of the pot, exploitability
  0.18 %).
- `lock_ip_cbet70_Kh7d2c`: 15.80 / 39.20 -> 15.86 / 39.14 chips (pot 55: 0.1 %).
- `turn_3bp_Ac9d4hJs`: root check 24.4 % -> 22.5 %, bet 68.2 % -> 70.1 %. `3bp_co_btn_QhJh3c`: check 85.6 % ->
  83.9 %. `srp100_Th9h8c`, `3bp_co_btn_Ts8c4d`, `3bp_bb_btn_Ac9d4h`, `mtt_bubble_srp_Kh7d2c`: 1-5 percentage points
  at the root, or a few hundredths of a chip. `srp40_QdTd7c`: one root frequency 15.4 % -> 14.8 %.

These are what a solve stopped at 0.2-0.5 % of the pot leaves open: a root mix can drift a few points between checks.
The fix changes which decisions get averaged, so the solve passes through other points on the way.

## Speed (noisy)

Per-iteration solve time, fix / base, over the 29 spots that took over 20 s (the stall spot left out): median 1.004,
mean 0.985, range 0.57-1.28; total solve time 6380 s fix and 6482 s base. Each pair ran side by side at load 30-50.
This shows no slowdown within the noise. It does not rule out the 5-10 % per iteration that results/b200_stall
measured: that needs `scripts/bench.sh lock --quiet` on a quiet machine, e.g. both binaries on 3-4 flop spots with
`--reps 3`.

## Suite compare

`quality_suite compare ../quality_suite/baseline-macos-aarch64.json raw/fix --subset` (`raw/compare_fix.txt`; exit 1)
flags every spot with an ACCURACY rise (relative 2 % + 0.002), CONVERGENCE (more than one check interval past the
baseline) or ANSWER move, including spots still under their target. The same compare of base gives
`raw/compare_base.txt`. Its only flag is fgs_depth1_4way, whose exploitability fell, so ANSWER is the reason.

Flagged for fix (18 of 48 compared spots): ACCURACY on 3bp_bb_btn_Ac9d4h, 3bp_co_btn_9s9d4c, 3bp_co_btn_QhJh3c,
lock_ip_cbet70_Kh7d2c, mtt_bubble_srp_Kh7d2c, river_srp100_Kh7d2c5s9h, srp100_As8h3d, srp40_8h6h5c; CONVERGENCE on
3bp_co_btn_Ts8c4d, icm_ft9_srp_Kh7d2c, srp100_Th9h8c; ANSWER only on lock_river_overfold, srp40_QdTd7c,
turn_3bp_Ac9d4hJs; and the 4 preflop flags that base has too (below). Every ACCURACY flag is still under the spot's
target.

Flagged for base (4): fgs_depth1_4way and pushfold_6max_icm_ft (ANSWER: /ev moved 0.03-0.04 chips, a frequency
0.6 points) and MEMORY on fgs_depth1_4way, pushfold_6max_icm_ft, pushfold_hu_10bb and raise_tree_hu_20bb (61-310 MB
against 7-240 MB). base and fix give identical preflop numbers, so these come from preflop changes merged into
batch-1222e after the baseline was recorded (the preflop GPU and model-Metal merges are the likely source), not from
this fix. They will flag on any branch until the rebaseline.

These tolerances suit refactors that should not change answers at all. A solver fix changes which numbers each check
lands on, so a fix like this one always trips them: the call is whether each spot still reaches its target with
answers within solve noise. Every spot does. The baseline should be re-recorded with the merge
(`quality_suite baseline OUT results/quality_suite/baseline-macos-aarch64.json`, ideally a full run with the 3-way
spots, under `bench.sh lock --quiet` so the timings count). This branch does not change it.

## Files

- `run_ab.sn`, `table_ab.sn`: the runner and the table.
- `raw/base/<spot>/`, `raw/fix/<spot>/`: each spot's results.jsonl, summary.json, summary.md and stderr.txt.
- `raw/base/summary.json`, `raw/fix/summary.json`: merged (same format as a suite run, so `compare` reads them).
- `raw/table_ab.md`, `raw/compare_fix.txt`, `raw/compare_base.txt`, `raw/jobs.log`, `raw/runner.out`.

## Not done

- Quiet timings (`bench.sh lock --quiet`).
- The 3-way spots (the 3-way solver's walk is not fixed yet).
- GPU kernels: the suite is CPU only. results/zero_reach_fix_2026-12-23 covers Metal. CubeCL tests are still not run.
- No rebaseline (by design).
