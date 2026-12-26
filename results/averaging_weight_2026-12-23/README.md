# A higher averaging weight in 2-way solves (2026-12-23)

**Question.** The answer is an average over all iterations, with iteration t weighted by t^2. Does t^3 or t^4 reach the same
accuracy in fewer iterations? The idea of raising it for flops and turns is GTOpen's (1.66.1, Apache-2.0), re-implemented;
no code copied.

**Status: measured on 31 flops at two depths, 12 turns and 8 rivers down to 0.1 %; t^4 never needed more iterations than t^2. Not a default in the version measured here;** since 2026-12-24 solves that start on the turn use t^4 (`../averaging_weight_fast_2026-12-24`). In the measured version `dcfr-g3` and `dcfr-g4` are options of the CPU kernel only.

**Later check (2026-12-24):** on 2,000 random rivers with polarised ranges (one player holds some of the strongest and weakest hands, the other only hands in between) t^4 still saved 17 % at the median (to 0.1 %), but needed more iterations than t^2 in 102 of them, up to 1.8 times as many (163 at 0.3 %, 575 at 0.01 %). So "never more" holds for the ranges below, not in general. Raw counts: `../averaging_weight_fast_2026-12-24/raw/polar.tsv` (columns `it_0.3`, `it_0.1` and `it_0.01`: iterations to that target; `dcfr` is t^2, `dcfr-g4` is t^4).

Iterations to the target (checked every 5; counts are deterministic, so machine load does not change them):

| Spot (`kernel_bench`) | 0.5 %: t^2 | t^3 | t^4 | 0.3 %: t^2 | t^3 | t^4 | t^4 saves at 0.3 % |
|---|---|---|---|---|---|---|---|
| river_srp | 45 | 40 | 40 | 60 | 55 | 55 | 8 % |
| turn_srp | 90 | 90 | 90 | 120 | 115 | 110 | 8 % |
| flop_small (Kh7d2c) | 100 | 90 | 85 | 125 | 115 | 110 | 12 % |
| flop_twotone (Ks7s2h) | 90 | 80 | 75 | 115 | 100 | 95 | 17 % |
| flop_mono (Ks7s2s) | 85 | 75 | 75 | 110 | 100 | 95 | 14 % |

Tighter targets (`raw/tight/`, run with targets of 0.2 % and 0.1 %; the files' column names still say 0.5 and 0.3, the
first and second target):

| Spot | storage | 0.2 %: t^2 | t^3 | t^4 | 0.1 %: t^2 | t^3 | t^4 | t^4 saves at 0.1 % |
|---|---|---|---|---|---|---|---|---|
| river_srp | f32 | 75 | 65 | 65 | 105 | 95 | 95 | 10 % |
| river_srp | 16-bit | 80 | 75 | 70 | 120 | 110 | 105 | 13 % |
| turn_srp | f32 | 150 | 140 | 135 | 215 | 200 | 195 | 9 % |

On a rented 16-core machine, every spot in both storage formats (`results/gpu_cloud_averaging_weight/raw/`, commit 61deea219; targets 0.3 % and
0.1 %, while the files' column names and log lines still say 0.5 and 0.3, the first and second target):

| Spot | storage | 0.3 %: t^2 | t^3 | t^4 | 0.1 %: t^2 | t^3 | t^4 | t^4 saves at 0.1 % |
|---|---|---|---|---|---|---|---|---|
| river_srp | f32 | 60 | 55 | 55 | 105 | 95 | 95 | 10 % |
| river_srp | 16-bit | 65 | 60 | 60 | 120 | 110 | 105 | 13 % |
| turn_srp | f32 | 120 | 115 | 110 | 215 | 200 | 195 | 9 % |
| turn_srp | 16-bit | 120 | 115 | 110 | 210 | 195 | 190 | 10 % |
| flop_small (Kh7d2c) | f32 | 125 | 115 | 110 | 240 | 230 | 230 | 4 % |
| flop_small (Kh7d2c) | 16-bit | 130 | 115 | 115 | 230 | 215 | 210 | 9 % |
| flop_srp20 | f32 | 260 | 235 | 225 | 600 | 565 | 555 | 8 % |
| flop_srp20 | 16-bit | 240 | 220 | 210 | 595 | 575 | 575 | 3 % |
| flop_twotone (Ks7s2h) | f32 | 115 | 100 | 95 | 205 | 185 | 180 | 12 % |
| flop_twotone (Ks7s2h) | 16-bit | 115 | 100 | 95 | 200 | 185 | 180 | 10 % |
| flop_mono (Ks7s2s) | f32 | 110 | 100 | 95 | 200 | 185 | 180 | 10 % |
| flop_mono (Ks7s2s) | 16-bit | 110 | 100 | 95 | 200 | 185 | 180 | 10 % |

On flops the saving shrinks as the target tightens (12-17 % to 3-12 %), on the turn and river it does not; no spot needed more iterations.

## Every kind of board (2026-12-24)

`../gpu_cloud_averaging_boards` (commit 61deea219, 16 threads of an EPYC 9655P, `scripts/gpu-cloud/averaging_weight.sh`):
108 runs, none skipped, all solved to 0.1 %. BTN vs BB ranges, chip EV; "short" is a flop with 1,000 behind instead of
3,500. Iterations saved against t^2, median (smallest to largest):

| Street | Runs | 0.3 %: t^3 | t^4 | 0.1 %: t^3 | t^4 |
|---|---|---|---|---|---|
| Flop, f32 | 31 | 10 % (4 to 14) | 14 % (7 to 18) | 9 % (4 to 12) | 11 % (4 to 15) |
| Flop, 16-bit | 6 | 11 % (9 to 13) | 14 % (9 to 17) | 8 % (7 to 10) | 10 % (8 to 12) |
| Short flop, f32 | 31 | 9 % (0 to 18) | 11 % (0 to 18) | 11 % (7 to 14) | 15 % (8 to 20) |
| Turn, f32 | 12 | 6 % (4 to 11) | 9 % (6 to 12) | 7 % (5 to 10) | 8 % (3 to 14) |
| Turn, 16-bit | 12 | 6 % (4 to 11) | 8 % (4 to 12) | 7 % (4 to 10) | 9 % (3 to 12) |
| River, f32 | 8 | 8 % (0 to 25) | 8 % (0 to 50) | 6 % (3 to 33) | 6 % (0 to 33) |
| River, 16-bit | 8 | 7 % (0 to 20) | 8 % (0 to 50) | 4 % (3 to 33) | 7 % (0 to 33) |
| All | 108 | 9 % | 11 % | 8 % | 11 % |

- No run needed more iterations, on any board type. The river's large values are one trivial board that needs 10 to 15 iterations.
- t^4 beats t^3 as a rule; on 6 of the 108 runs it needs 5 iterations more than t^3 at 0.1 % (checks are 5 apart).
- **Time is saved less than iterations so far:** t^4 takes 4 % less time than t^2 on flops (median), 11 % on short flops, 4 % on
  turns, and 4 % more on rivers (32-bit, to 0.1 %). On the one flop with two bet sizes (`flop_srp20`, first list) it took 9 % more in 32-bit
  storage and 1 % less in 16-bit. The reason is the test's code path, not the weight: `dcfr` runs in the fast loop
  (`iterate_dcfr`), the two options in the general kernel, which is about 3 to 11 % slower per iteration. Whether the whole saving
  shows in time once the exponent is in the fast loop is not measured yet. One repeat per run, `dcfr` always first.

<details><summary>All 108 runs: iterations</summary>

| Board | Storage | 0.3 %: t^2 | t^3 | t^4 | 0.1 %: t^2 | t^3 | t^4 |
|---|---|---|---|---|---|---|---|
| flop 4h4d2c | f32 | 110 | 100 | 95 | 190 | 175 | 170 |
| flop 5h4d2c | f32 | 105 | 95 | 95 | 195 | 180 | 180 |
| flop 6s5s4d | f32 | 105 | 95 | 90 | 185 | 170 | 165 |
| flop 6s5s4s | f32 | 115 | 105 | 100 | 205 | 185 | 180 |
| flop 7h5d3c | f32 | 105 | 95 | 95 | 190 | 175 | 170 |
| flop 7h7d7c | f32 | 110 | 95 | 95 | 185 | 165 | 165 |
| flop 8d8c3h | f32 | 135 | 125 | 125 | 245 | 230 | 225 |
| flop 8s7s3d | f32 | 120 | 110 | 105 | 220 | 205 | 200 |
| flop 9h6d2c | f32 | 110 | 105 | 100 | 200 | 185 | 185 |
| flop 9h6d2c | 16-bit | 110 | 100 | 100 | 200 | 185 | 185 |
| flop 9h8d7c | f32 | 115 | 105 | 100 | 210 | 195 | 195 |
| flop 9h8d7c | 16-bit | 115 | 105 | 100 | 210 | 190 | 185 |
| flop 9h9d4c | f32 | 125 | 120 | 115 | 250 | 240 | 240 |
| flop 9s5s2d | f32 | 105 | 95 | 90 | 190 | 175 | 175 |
| flop 9s7s4s | f32 | 120 | 105 | 100 | 215 | 195 | 190 |
| flop 9s7s4s | 16-bit | 120 | 105 | 100 | 215 | 195 | 190 |
| flop Ah8d3c | f32 | 120 | 105 | 100 | 200 | 180 | 175 |
| flop AhAd6c | f32 | 155 | 140 | 135 | 265 | 240 | 235 |
| flop AhKdQc | f32 | 100 | 90 | 85 | 175 | 160 | 160 |
| flop As8s3s | f32 | 115 | 105 | 100 | 205 | 185 | 185 |
| flop As9s4h | f32 | 110 | 95 | 90 | 185 | 165 | 165 |
| flop Jh8d5c | f32 | 110 | 95 | 90 | 190 | 170 | 170 |
| flop JsJd6s | f32 | 120 | 110 | 105 | 210 | 195 | 190 |
| flop Kh4d4c | f32 | 145 | 135 | 130 | 250 | 230 | 225 |
| flop Kh7d2c | f32 | 125 | 115 | 110 | 240 | 230 | 230 |
| flop Kh7d2c | 16-bit | 130 | 115 | 115 | 230 | 215 | 210 |
| flop KhKd7c | f32 | 135 | 120 | 115 | 230 | 210 | 205 |
| flop KhKd7c | 16-bit | 135 | 120 | 115 | 230 | 210 | 205 |
| flop Ks7s2h | f32 | 115 | 100 | 95 | 205 | 185 | 180 |
| flop Ks7s2h | 16-bit | 115 | 100 | 95 | 200 | 185 | 180 |
| flop Ks7s2s | f32 | 110 | 100 | 95 | 200 | 185 | 180 |
| flop Qh8d3c | f32 | 110 | 100 | 95 | 190 | 170 | 170 |
| flop QhJdTc | f32 | 90 | 80 | 75 | 150 | 135 | 130 |
| flop QsJs7d | f32 | 100 | 90 | 85 | 170 | 150 | 145 |
| flop QsJs9s | f32 | 125 | 110 | 105 | 215 | 195 | 190 |
| flop Th6d2c | f32 | 110 | 100 | 95 | 190 | 175 | 175 |
| flop Ts9s5d | f32 | 100 | 90 | 85 | 170 | 155 | 150 |
| river 4h4d2cAs5d | f32 | 70 | 65 | 65 | 135 | 130 | 125 |
| river 4h4d2cAs5d | 16-bit | 70 | 65 | 65 | 135 | 130 | 125 |
| river 9h6d2cThJh | f32 | 65 | 65 | 65 | 135 | 130 | 135 |
| river 9h6d2cThJh | 16-bit | 65 | 65 | 65 | 135 | 130 | 135 |
| river AhKdQcJsTh | f32 | 10 | 10 | 5 | 15 | 10 | 10 |
| river AhKdQcJsTh | 16-bit | 10 | 10 | 5 | 15 | 10 | 10 |
| river As9s4h9d9c | f32 | 60 | 50 | 50 | 120 | 110 | 115 |
| river As9s4h9d9c | 16-bit | 60 | 50 | 50 | 120 | 115 | 115 |
| river Kh7d2c5s9h | f32 | 60 | 55 | 55 | 105 | 95 | 95 |
| river Kh7d2c5s9h | 16-bit | 65 | 60 | 60 | 120 | 110 | 105 |
| river KhKd7c7s2d | f32 | 80 | 60 | 60 | 150 | 145 | 145 |
| river KhKd7c7s2d | 16-bit | 75 | 60 | 60 | 160 | 155 | 150 |
| river Ks7s2h4sQd | f32 | 60 | 55 | 55 | 105 | 95 | 95 |
| river Ks7s2h4sQd | 16-bit | 60 | 55 | 55 | 105 | 95 | 95 |
| river Ks7s2s3d8s | f32 | 60 | 60 | 60 | 130 | 125 | 125 |
| river Ks7s2s3d8s | 16-bit | 60 | 60 | 60 | 130 | 125 | 125 |
| short 4h4d2c | f32 | 50 | 45 | 45 | 80 | 70 | 65 |
| short 5h4d2c | f32 | 45 | 45 | 40 | 75 | 70 | 65 |
| short 6s5s4d | f32 | 40 | 35 | 35 | 65 | 60 | 55 |
| short 6s5s4s | f32 | 45 | 40 | 40 | 75 | 65 | 60 |
| short 7h5d3c | f32 | 45 | 40 | 40 | 65 | 60 | 55 |
| short 7h7d7c | f32 | 55 | 50 | 45 | 80 | 70 | 70 |
| short 8d8c3h | f32 | 55 | 50 | 50 | 90 | 80 | 75 |
| short 8s7s3d | f32 | 35 | 35 | 35 | 55 | 50 | 50 |
| short 9h6d2c | f32 | 40 | 40 | 40 | 65 | 60 | 55 |
| short 9h8d7c | f32 | 40 | 35 | 35 | 60 | 55 | 55 |
| short 9h9d4c | f32 | 55 | 50 | 50 | 95 | 85 | 80 |
| short 9s5s2d | f32 | 40 | 35 | 35 | 60 | 55 | 50 |
| short 9s7s4s | f32 | 40 | 40 | 35 | 65 | 60 | 55 |
| short Ah8d3c | f32 | 75 | 70 | 70 | 130 | 115 | 110 |
| short AhAd6c | f32 | 75 | 65 | 65 | 125 | 115 | 110 |
| short AhKdQc | f32 | 55 | 50 | 50 | 100 | 90 | 85 |
| short As8s3s | f32 | 55 | 45 | 45 | 90 | 80 | 80 |
| short As9s4h | f32 | 60 | 55 | 50 | 105 | 90 | 90 |
| short Jh8d5c | f32 | 45 | 40 | 40 | 70 | 65 | 60 |
| short JsJd6s | f32 | 45 | 45 | 40 | 75 | 65 | 60 |
| short Kh4d4c | f32 | 55 | 50 | 50 | 90 | 80 | 75 |
| short Kh7d2c | f32 | 65 | 60 | 55 | 105 | 95 | 90 |
| short KhKd7c | f32 | 50 | 45 | 45 | 80 | 70 | 70 |
| short Ks7s2h | f32 | 60 | 55 | 50 | 100 | 90 | 90 |
| short Ks7s2s | f32 | 55 | 50 | 45 | 90 | 80 | 80 |
| short Qh8d3c | f32 | 55 | 50 | 45 | 90 | 80 | 80 |
| short QhJdTc | f32 | 50 | 45 | 45 | 85 | 75 | 70 |
| short QsJs7d | f32 | 50 | 45 | 45 | 85 | 75 | 70 |
| short QsJs9s | f32 | 50 | 45 | 45 | 80 | 70 | 70 |
| short Th6d2c | f32 | 45 | 40 | 40 | 75 | 65 | 65 |
| short Ts9s5d | f32 | 40 | 35 | 35 | 65 | 60 | 55 |
| turn 4h4d2cAs | f32 | 130 | 120 | 120 | 215 | 195 | 185 |
| turn 4h4d2cAs | 16-bit | 130 | 120 | 115 | 210 | 190 | 185 |
| turn 9h6d2cTh | f32 | 90 | 85 | 80 | 170 | 160 | 160 |
| turn 9h6d2cTh | 16-bit | 90 | 85 | 80 | 165 | 155 | 155 |
| turn 9h8d7c6s | f32 | 150 | 140 | 135 | 245 | 225 | 215 |
| turn 9h8d7c6s | 16-bit | 120 | 115 | 110 | 215 | 195 | 190 |
| turn 9s7s4s2s | f32 | 115 | 105 | 105 | 205 | 185 | 180 |
| turn 9s7s4s2s | 16-bit | 115 | 105 | 105 | 285 | 265 | 255 |
| turn AhKdQcJs | f32 | 90 | 85 | 85 | 155 | 145 | 150 |
| turn AhKdQcJs | 16-bit | 85 | 80 | 80 | 150 | 140 | 145 |
| turn As9s4h9d | f32 | 120 | 115 | 110 | 215 | 200 | 200 |
| turn As9s4h9d | 16-bit | 130 | 120 | 120 | 230 | 215 | 210 |
| turn Kh7d2c5s | f32 | 120 | 115 | 110 | 215 | 200 | 195 |
| turn Kh7d2c5s | 16-bit | 120 | 115 | 110 | 210 | 195 | 190 |
| turn Kh7d2cKs | f32 | 110 | 100 | 100 | 200 | 185 | 180 |
| turn Kh7d2cKs | 16-bit | 110 | 100 | 100 | 195 | 180 | 175 |
| turn KhKd7c7s | f32 | 105 | 100 | 95 | 190 | 180 | 185 |
| turn KhKd7c7s | 16-bit | 120 | 115 | 115 | 215 | 205 | 205 |
| turn Ks7s2h4s | f32 | 85 | 80 | 75 | 165 | 150 | 150 |
| turn Ks7s2h4s | 16-bit | 85 | 80 | 80 | 155 | 145 | 140 |
| turn Ks7s2s3d | f32 | 90 | 80 | 80 | 295 | 280 | 275 |
| turn Ks7s2s3d | 16-bit | 85 | 80 | 80 | 270 | 260 | 250 |
| turn QsJs7d8c | f32 | 90 | 80 | 80 | 160 | 150 | 150 |
| turn QsJs7d8c | 16-bit | 90 | 80 | 80 | 160 | 150 | 150 |

</details>


**Paper:** `paper/heavier_average.pdf` (LaTeX source beside it).

**Ante structure:** none; pot 1,000 chips, 3,500 behind on the flop and 2,000 on the turn and river. Seconds in `raw/` were
taken on a shared, busy machine: not timings.

**Not measured here:** the exponent in the fast loop, full bet menus, narrow ranges, 3-way, node locks and re-solves, the
GPU kernels (they run t^2 only), and repeated timings.

Command: `cargo run --release -p theta-postflop --example kernel_bench -- SPOT dcfr,dcfr-g3,dcfr-g4 1`
