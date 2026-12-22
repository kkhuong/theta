# 16-bit storage rounding: exact dither (BUGS.md row 7) and 3-way stochastic rounding (row 8), 2026-12-22

Branch theta-audit-icm-16bit. Both changes are **off by default** (they change answers): `THETA_EXACT_DITHER=1`
(`tree::set_exact_dither`) and `THETA_MULTIWAY_STOCHASTIC=1` (`multiway::tree::set_stochastic_rounding`). The owner
decides the defaults from the numbers below.

- **Row 7.** The 16-bit rows round stochastically as `(x * enc + dither).floor()` in f32. Near a row's top (codes
  32768-65535) f32 keeps 8 bits below the point, so only 8-9 of the dither's 24 bits count and a code steps up about
  1/512 of a code too often. `tree::sr16_exact` takes the product exactly (its remainder by FMA, or f64 where there
  is no FMA; the GPU kernels use `fma`, the same bits) and decides the step exactly. Test: over all 2^24 dither values
  the exact path matches the true product; the default formula is off by more than 1/1024 of a code. Metal and
  CubeCL-native-Metal are bit-equal to the CPU in the exact mode.
- **Row 8.** 3-way 16-bit rows (`multiway::tree::Packed::store`) round to nearest. With the switch they round as
  heads-up rows do (`THETA_STOCHASTIC_ROUNDING`'s mode, the sums stochastically by default).

Example: `cargo run --release -p theta-postflop --example sr16_exact_eval -- hu SPOT ITERATIONS | 3way river|turn
MODE ITERATIONS | store`. Every solve is deterministic (two runs of turn_srp are byte-identical).

## Heads-up (exploitability % of the pot, equal iterations)

BB vs BTN SRP, pot 1000, no ante (dead money only), DCFR with its average, isomorphism on. turn_srp: Kh7d2c5s, 2000
behind, 33/75 % + all-in. flop_mono: Ks7s2s, 3500 behind, 75 % + all-in. 16-bit nearest = `THETA_STOCHASTIC_ROUNDING=0`;
default = stochastic sums with the dither added in f32 (main today); exact = default + `THETA_EXACT_DITHER=1`.

| spot | storage | at 200 it | at 400 it | at the end | iterations to 0.1 / 0.05 / 0.02 % | ms per iteration (quiet) |
|---|---|---|---|---|---|---|
| turn_srp (800) | f32 | 0.1056 | 0.0965 | 0.0190 | 210 / 300 / 790 | 2.34 |
| turn_srp | 16-bit nearest | 0.1258 | 0.0618 | 0.0582 (stalled) | 240 / never / never | 2.45 |
| turn_srp | 16-bit default | 0.1083 | 0.0328 | **0.0092** | 210 / 310 / 530 | 2.97 |
| turn_srp | 16-bit exact | 0.1083 | 0.0328 | **0.0092** | 210 / 310 / 530 | 3.18 |
| flop_mono (600) | f32 | 0.0980 | 0.0284 | 0.0141 | 200 / 300 / 490 | 31.0 |
| flop_mono | 16-bit nearest | 0.1294 | 0.0772 | 0.0729 (stalled) | 260 / never / never | 32.8 |
| flop_mono | 16-bit default | 0.0982 | 0.0282 | **0.0146** | 200 / 290 / 490 | 41.7 |
| flop_mono | 16-bit exact | 0.0982 | 0.0282 | **0.0146** | 200 / 290 / 490 | 45.2 |

- Exact against default: the same curve to within 1e-5 % of the pot at every check on both spots (the bias it removes
  is about 3e-8 of a row's scale). It costs about 7-8 % per iteration (turn 3.18 vs 2.97 ms, flop 45.2 vs 41.7 ms).
- The rounding loop alone (`store`, 4096 rows x 1081 entries, 4 runs): default 1.5-2.4 ns per entry, exact 2.8-3.4 ns.
- Default against nearest: nearest is 20-27 % faster per iteration (turn 2.45 vs 2.97 ms, flop 32.8 vs 41.7 ms) but
  stalls at 0.058 % / 0.073 % and never reaches 0.05 %; the default reaches 0.05 % in 310 / 290 iterations. (The cost
  of the default's stochastic sums is higher than the 10-15 % measured on 2026-12-20, whose times were under heavy
  load.)

## 3-way (largest best-response gain, % of the pot)

Chip EV, pot 10, 30 behind each, no rake, no antes or blinds; bets 33/75 %, raise 60 %, all-in; THREADS=3. River
Ks7d2c9h4s, turn Ks7d2c9h; ranges in the example. nearest = main today; stochastic = `THETA_MULTIWAY_STOCHASTIC=1`;
exact = that + `THETA_EXACT_DITHER=1`.

| spot | f32 | 16-bit nearest | 16-bit stochastic | 16-bit exact |
|---|---|---|---|---|
| river, 800 it | 1.8644 | 1.0386 | 1.0165 | 1.0166 |
| river, 3,200 it | 1.8514 | 1.0188 | **0.9986** | 0.9987 |
| turn, 200 it | 1.2788 | 1.2400 | 1.2149 | 1.2149 |
| turn, 400 it | 1.2764 | 0.6199 | **0.5789** | 0.5789 |

- Stochastic sums: 2 % lower on the river, 7 % on the turn at 400 iterations. Exact = stochastic again.
- Speed (river, 800 it, two quiet runs each): nearest 1.10 s, stochastic 1.12-1.15 s, exact 1.13-1.14 s: within 2-4 %.
  Turn times (run1_loaded, load 30-87) are not usable for speed.
- Odd, not from this change: f32 levels off well above 16-bit on both spots (1.85 % vs 1.0 % river, 1.28 % vs 0.58 %
  turn). No 3-player convergence guarantee, but this matches the open leafnet3 item and is reported to the 3-way owner.

## Recommendation

1. Heads-up default: keep it (stochastic sums, f32 dither). Exact (row 7) buys nothing measurable and costs 7-8 %;
   keep it as an opt-in switch, and keep row 7 open as "fixed behind a switch, not the default".
2. 3-way: make stochastic sums the default (`THETA_MULTIWAY_STOCHASTIC` on): a small but consistent accuracy gain
   at no measurable cost on the river; same rounding as heads-up. Not flipped here: it changes 3-way answers.

## Files and machine

`run1_loaded/`: first run (all spots, 3-way at 3,200 / 400 iterations; load average 30-87, times not usable).
`run2_quiet/`: under `scripts/bench.sh lock --quiet` (quiet wait capped at 10 min; load average 10.9 at its start):
store microbench, turn_srp twice, flop_mono, 3-way river twice per mode. M3 Pro, release build.
