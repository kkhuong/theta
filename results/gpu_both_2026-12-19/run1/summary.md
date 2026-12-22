| case | cpu | gpu | both | best | both vs best single | GPU share (both) |
|---|---|---|---|---|---|---|
| turn:30:plain:f32 | 3.1311 | 3.1714 | 3.7043 | cpu | 0.85x | 0.35, 0.44, 0.28 |
| turn:30:plain:li | 3.1181 | 2.8546 | 2.9328 | gpu | 0.97x | 0.41, 0.59, 0.63 |
| flop:8:plain:f32 | 45.0026 | 124.6306 | 118.8306 | cpu | 0.38x | 0.62, 0.61, 0.63 |
| flop:8:plain:li | 58.9801 | 115.3082 | 118.2190 | cpu | 0.50x | 0.68, 0.66, 0.65 |

n = 3 per cell; ms per iteration (gpu_bench, warm-up iteration excluded).
