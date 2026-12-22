# 16-bit storage: stochastic rounding of the strategy sums by default (2026-12-20, branch theta-default-sr16)

The owner approved (2026-12-20) making strategy-sum stochastic rounding the default of the 16-bit storage
(`"storage": "16bit"`, and `auto` when f32 does not fit). Before, the u16 strategy sums were rounded to nearest and a
16-bit solve stalled at 0.3-0.65 % of the pot (results/storage_compare_2026-12-20/README.md, "Finding on the way").

## What changed

- theta-postflop `tree.rs`: `THETA_STOCHASTIC_ROUNDING` unset (or empty, `strategy`, an unknown value) now means
  mode 2, the strategy sums rounded stochastically and the regrets to nearest. `0` / `off` / `false` / `nearest` is
  the old behaviour (everything to nearest); `1` / `on` / `true` / `all` rounds the regrets too. In code:
  `tree::set_stochastic_rounding(false)` or `set_stochastic_rounding_strategy_only(false)` turn it off.
  `stochastic_mode_from_env` is the parse (unit test `stochastic_mode_tests`).
- **Deterministic**: there is no RNG and no seed. The dither is a hash of the row's scale, its first and last value
  and the entry's index (`dither_seed`, `dither`), so the same solve gives the same bits every run and on any thread
  count. `tests/sr16_default.rs` checks it: two default 16-bit solves give the same exploitability and root strategy
  bit for bit; turning it off gives different bits; turning it back on gives the default's bits again.
- Docs: USAGE.md "16-bit rounding" (after "Storage auto"), docs/reference/solver.md "16-bit rows", the theta-postflop
  README, the `storage` description of `postflop_solve` (ops golden and docs/operations.md regenerated).
- Goldens: none changed. No golden solves with 16-bit storage (the full suite, 1330 tests, passed unchanged).

## Before / after

`examples/stochastic_eval.rs` (release build), BB vs BTN SRP ranges in the example, pot 1000, no ante (dead money
only), DCFR with its average, 16-bit storage with the sums rounded to nearest (before) or stochastically (after,
the default); f32 and both-stochastic for reference. Exploitability % of the pot every 10 iterations:
`turn_srp_800.tsv` (Kh7d2c5s, 2000 behind, 33/75 % + all-in), `flop_mono_600.tsv` (Ks7s2s, 3500 behind, 75 % +
all-in).

| spot | storage | it to 0.1 % | it to 0.05 % | it to 0.02 % | at the end | s (whole run) |
|---|---|---|---|---|---|---|
| turn_srp | f32 | 210 | 300 | 790 | 0.0190 % (800 it) | 2.6 |
| turn_srp | 16-bit, nearest (before) | 240 | never | never | 0.0582 % (stalled from 500 it) | 2.7-2.8 |
| turn_srp | **16-bit, stochastic sums (after)** | **210** | **310** | **530** | **0.0092 %** | 3.0-3.2 |
| turn_srp | 16-bit, all stochastic | 220 | 310 | 550 | 0.0098 % | 3.6-3.7 |
| flop_mono | f32 | 200 | 300 | 490 | 0.0140 % (600 it) | 30.8 |
| flop_mono | 16-bit, nearest (before) | 260 | never | never | 0.0729 % (stalled from 400 it) | 22.3 |
| flop_mono | **16-bit, stochastic sums (after)** | **200** | **290** | **490** | **0.0146 %** | 24.8 |
| flop_mono | 16-bit, all stochastic | 200 | 290 | 520 | 0.0155 % | 28.1 |

- **Accuracy**: with the sums rounded to nearest, 16-bit never reaches 0.05 % on either spot (stuck at 0.058 % and
  0.073 %). With the new default it follows f32 iteration for iteration (same iterations to 0.1 % and 0.05 %) and
  ends 6x (turn) and 5x (flop) closer to the equilibrium than the old default. Rounding the regrets too gives nothing
  more and costs time (as found on 2026-12-14 and in storage_compare).
- **Time**: about +10-15 % per iteration against round-to-nearest (turn 3.0-3.2 s vs 2.7-2.8 s; flop 24.8 vs 22.3 s),
  for the hash and the floor. Iterations to any target at or below 0.1 % are fewer, so the time to such a target is
  lower (to 0.1 %: 210 vs 240 iterations on the turn, 200 vs 260 on the flop).
- **Noise**: measured at 10:40-10:50 local, outside the night window, with the machine loaded by other agents (load
  average 40-55; not under `scripts/bench.sh lock --quiet`). Iteration counts and exploitability are exact (the run
  is deterministic). Turn times are the range of the last 3 of 7 runs of the whole program (the first runs were 2-8x
  slower under the load: `turn_srp_800_times.log`); flop times are one run each and only indicative. Times include
  an exploitability check every 10 iterations.

## Files

`turn_srp_800.tsv`, `turn_srp_800.log`, `turn_srp_800_times.log`, `flop_mono_600.tsv`, `flop_mono_600.log`, and the
load at start and end (`*.uptime`). Command:
`cargo run --release -p theta-postflop --example stochastic_eval -- turn_srp 800` (and `flop_mono 600`).
