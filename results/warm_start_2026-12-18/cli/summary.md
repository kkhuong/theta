| spot | storage (coarse) | reps | iterations cold / warm (coarse) | to 0.5 / 0.3 / 0.2 %: cold vs warm | wall s cold / warm (median) | time warm / cold | peak RSS MB cold / warm | exploitability % cold / warm |
|---|---|---|---|---|---|---|---|---|
| flop_Qs8s3s | 16bit (f32) | 3 | 533 / 433 (62) | 333 vs 233 / 533 vs 433 / None vs None | 212.45 / 186.57 | 0.88x | 1908 / 1850 | 0.2946 / 0.2808 |
| flop_Th9h6c | compact (f32) | 2 | 483 / 583 (150) | 433 vs 583 / 483 vs 583 / None vs None | 516.14 / 637.05 | 1.23x | 1236 / 1758 | 0.2697 / 0.2469 |
| turn_Ah9d4cJs | f32 (f32) | 3 | 187 / 233 (50) | 120 vs 120 / 150 vs 187 / 187 vs 233 | 2.67 / 3.37 | 1.26x | 279 / 281 | 0.1769 / 0.1366 |
| turn_Ks7d2c4h | f32 (f32) | 3 | 333 / 233 (50) | 120 vs 120 / 187 vs 187 / 333 vs 233 | 6.76 / 5.16 | 0.76x | 354 / 356 | 0.1685 / 0.1499 |
| turn_Qs8s3s2d | f32 (f32) | 3 | 433 / 283 (50) | 150 vs 187 / 333 vs 233 / 433 vs 283 | 6.07 / 4.35 | 0.72x | 292 / 314 | 0.1535 / 0.1571 |
| turn_Th9h6c2d | f32 (f32) | 3 | 283 / 333 (40) | 96 vs 96 / 283 vs 120 / 283 vs 333 | 2.71 / 3.19 | 1.18x | 237 / 233 | 0.1815 / 0.1377 |

Wall time warm / cold per spot: flop_Qs8s3s 0.88, flop_Th9h6c 1.23, turn_Ah9d4cJs 1.26, turn_Ks7d2c4h 0.76, turn_Qs8s3s2d 0.72, turn_Th9h6c2d 1.18; median 1.03
