| case | cpu | gpu | both | split-0.3 | split-0.5 | best | both vs best single | GPU share (both) |
|---|---|---|---|---|---|---|---|---|
| turn:30:plain:compact | 3.2393 | 3.3951 | 2.4106 | 2.7806 | 2.2983 | split-0.5 | 1.34x | 0.46, 0.43, 0.42 |
| flop:8:plain:compact | 65.0315 | 148.6566 | 57.7746 | 59.8692 | 58.9285 | both | 1.13x | 0.44, 0.44, 0.44 |

n = 3 per cell; ms per iteration (gpu_bench, warm-up iteration excluded).
