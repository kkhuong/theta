# A higher averaging weight in heads-up solves (2026-12-23)

**Question.** The answer is an average over all iterations, with iteration t weighted by t^2. Does t^3 or t^4 reach the same
accuracy in fewer iterations? The idea of raising it for flops and turns is GTOpen's (1.66.1, Apache-2.0), re-implemented;
no code copied.

**Status: measured on five small trees; not a default.** `dcfr-g3` and `dcfr-g4` are options of the CPU kernel only.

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

Turn with 16-bit storage and the flops at these targets: not run here (stopped to free the machine); on the rented machine's
list (`scripts/gpu-cloud/averaging_weight.sh`).

**Ante structure:** none; pot 1,000 chips, 3,500 behind on the flop and 2,000 on the turn and river. Seconds in `raw/` were
taken on a shared, busy machine: not timings.

**Before it could become a default:** the tight targets on flops, full bet menus, 16-bit storage beyond the river, narrow ranges, 3-way, node locks
and re-solves; then the same exponent in the Metal and CubeCL twins with agreement tests, and real timings.

Command: `cargo run --release -p theta-postflop --example kernel_bench -- SPOT dcfr,dcfr-g3,dcfr-g4 1`
