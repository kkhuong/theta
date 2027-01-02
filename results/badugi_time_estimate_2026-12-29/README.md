# Badugi last-round time floor (2026-12-29)

Prototype only. Not the solver. One thread, `rustc -O -C target-cpu=native`, Apple M3 Pro, 11 cores, 18 GB. The machine was not idle-locked. Source lived in `/tmp/badugi_sweep_bench.rs` for the timing run.

Settings: all 270,725 four-card hands; stand-in ranks, not a Badugi evaluator; f32 inclusion-exclusion tables; 7 rounds; median reported.

| What | Median |
|---|---|
| Hand table build | 0.003–0.004 s |
| One win/tie/lose showdown sweep | 0.021–0.024 s |
| Last-round-like iteration: 2 players, 12 decisions, 3-action regret match, 11 showdowns, 10 folds | 0.55–0.57 s |

The first f32 disjoint check drifted by chips: summing 270,725 reaches in f32 is already loose. f64 inclusion-exclusion matches brute force to 5e-9 when the four-card term is included (`raw.txt`, last line). The solver accumulates showdown in f64.

Raw output: `raw.txt`.
