| case | cpu | gpu | both | split-0.5 | best | both vs best single | GPU share (both) |
|---|---|---|---|---|---|---|---|
| turn:30:plain:f32 | 2.1518 | 3.3598 | 1.9511 | 2.0956 | both | 1.10x | 0.35, 0.35, 0.20 |
| turn:30:plain:li | 2.3707 | 3.0390 | 2.0059 | 1.8861 | split-0.5 | 1.18x | 0.35, 0.35, 0.35 |
| flop:8:plain:f32 | 43.3165 | 125.3018 | 46.2192 | 47.3551 | cpu | 0.94x | 0.35, 0.35, 0.35 |
| flop:8:plain:li | 48.7315 | 116.2197 | 47.9551 | 41.9645 | split-0.5 | 1.02x | 0.35, 0.35, 0.35 |

n = 3 per cell; ms per iteration (gpu_bench, warm-up iteration excluded).
