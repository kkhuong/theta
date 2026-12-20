# Stochastic rounding in theta's 16-bit postflop storage (2026-12-14, stream W23)

GTOpen's CPU arenas store regrets as i16 and strategy sums as u16 "with reproducible stochastic rounding to retain
small changes". theta's 16-bit storage (`tree::Packed`, i16 regrets / u16 strategy sums with a scale per node, the
`compressed` build: theta-realize, Pio's compression) rounded to the nearest step. Added
`tree::set_stochastic_rounding` (and `THETA_STOCHASTIC_ROUNDING=1`, or `strategy` for the strategy sums only): each
stored value is `floor(x * scale + u)` with `u` uniform in [0, 1) from a hash of the entry's index and its row's
state (scale, first and last value), so a run gives the same bits on any thread count.

Measured with `cargo run --release -p theta-postflop --example stochastic_eval -- SPOT ITERATIONS` (theta's fast
DCFR, isomorphic build, BB defence vs BTN open ranges, pot 1000; exploitability in % of the pot every 10
iterations; 3 rayon threads on a machine shared with two other agents, so the times are relative only).

Turn Kh7d2c5s, stack 2000, bets 33/75 %, all-in, cap 2 (`turn_srp_800.tsv`):

| iteration | f32 | 16-bit nearest | 16-bit stochastic | stochastic strategy sums only |
|---|---|---|---|---|
| 100 | 0.4026 | 0.3850 | 0.4247 | 0.3773 |
| 200 | 0.1106 | 0.1240 | 0.1148 | 0.1063 |
| 300 | 0.0547 | 0.0741 | 0.0541 | 0.0502 |
| 400 | 0.0337 | 0.0605 | 0.0316 | 0.0319 |
| 500 | 0.0219 | 0.0538 | 0.0208 | 0.0205 |
| 600 | 0.0155 | **0.1303** | 0.0153 | 0.1046 |
| 800 | 0.0093 | 0.1022 | **0.0101** | 0.0506 |
| time (800 it) | 8.9 s | 9.3 s | 12.0 s | 10.9 s |

Flop Kh7d2c, stack 3500, bet 75 %, all-in (`flop_small.tsv`, first dither version, same rounding):

| iteration | f32 | 16-bit nearest | 16-bit stochastic |
|---|---|---|---|
| 120 | 0.3265 | 0.3342 | 0.3171 |
| 200 | 0.1260 | 0.1503 | 0.1257 |

Findings:
- Round-to-nearest 16-bit lags f32 from ~150 iterations and, on the turn, stalls near 0.05 % of the pot and then
  diverges (0.13 % at 600 iterations): small regret updates are rounded away. Stochastic rounding of both regrets and
  strategy sums follows f32 to 0.01 % of the pot (unbiased: the expected stored value is the exact one). Rounding only
  the strategy sums stochastically helps until ~500 iterations and then diverges like nearest: the regrets are the
  cause.
- Cost: about +30 % time per iteration (12.0 vs 9.3 s; the first dither, a full hash per entry, cost +46 % on the
  flop; the shipped one is one multiply per entry after a per-row seed).
- Decision: off by default, because theta's compressed solves (theta-realize: 2 % of the pot or 60 iterations) stop
  long before the difference appears and pay the time; recommended (`THETA_STOCHASTIC_ROUNDING=1`) for any 16-bit
  solve aimed below ~0.1 % of the pot. Pio-compatible walks are unchanged (they do not use `Packed`).
