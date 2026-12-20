| case | cpu | gpu | both | split-0.3 | split-0.5 | best | both vs best single | GPU share (both) |
|---|---|---|---|---|---|---|---|---|
| turn:30:plain:f32 | 2.1449 | 3.2013 | 2.1423 | 2.0683 | 2.1208 | split-0.3 | 1.00x | 0.29, 0.37, 0.16 |
| turn:30:plain:li | 2.3741 | 2.8491 | 2.1517 | 2.1044 | 1.8718 | split-0.5 | 1.10x | 0.35, 0.35, 0.33 |
| flop:8:plain:f32 | 43.5252 | 125.2418 | 47.1737 | 44.7142 | 46.3738 | cpu | 0.92x | 0.40, 0.38, 0.38 |
| flop:8:plain:li | 49.2549 | 116.2249 | 46.9885 | 44.6828 | 42.1167 | split-0.5 | 1.05x | 0.43, 0.43, 0.43 |

n = 3 per cell; ms per iteration (gpu_bench, warm-up iteration excluded).
