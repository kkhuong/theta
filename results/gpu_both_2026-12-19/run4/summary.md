| case | cpu | gpu | both | split-0.5 | best | both vs best single | GPU share (both) |
|---|---|---|---|---|---|---|---|
| turn:30:plain:f32 | 2.1013 | 3.1420 | 1.9957 | 2.0937 | both | 1.05x | 0.24, 0.24, 0.12 |
| turn:30:plain:li | 2.3830 | 2.9373 | 2.1627 | 1.8340 | split-0.5 | 1.10x | 0.27, 0.27, 0.27 |
| flop:8:plain:f32 | 43.4566 | 125.4521 | 45.9603 | 47.1017 | cpu | 0.95x | 0.38, 0.38, 0.37 |
| flop:8:plain:li | 50.4982 | 116.2633 | 44.7484 | 41.4745 | split-0.5 | 1.13x | 0.44, 0.44, 0.44 |

n = 3 per cell; ms per iteration (gpu_bench, warm-up iteration excluded).
