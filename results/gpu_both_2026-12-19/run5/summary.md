| case | cpu | gpu | both | split-0.3 | split-0.5 | split-0.7 | best | both vs best single | GPU share (both) |
|---|---|---|---|---|---|---|---|---|---|
| turn:30:plain:f32 | 2.1166 | 3.1938 | 2.0014 | 1.9787 | 2.1079 | 2.7280 | split-0.3 | 1.06x | 0.24, 0.38, 0.14 |
| turn:30:plain:li | 2.4111 | 3.0265 | 1.9189 | 2.1204 | 1.8481 | 2.3812 | split-0.5 | 1.26x | 0.45, 0.39, 0.37 |
| flop:8:plain:f32 | 43.8730 | 125.3901 | 46.9454 | 42.3018 | 47.2418 | 61.3494 | split-0.3 | 0.93x | 0.38, 0.38, 0.38 |
| flop:8:plain:li | 50.0269 | 116.1784 | 45.2755 | 49.0503 | 42.9149 | 55.6842 | split-0.5 | 1.10x | 0.44, 0.49, 0.45 |

n = 3 per cell; ms per iteration (gpu_bench, warm-up iteration excluded).
