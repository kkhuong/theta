device: CubeCL cuda: NVIDIA L4; CPU threads: 5; runouts 8; spots: small

### Speed: 400000 deals per run, medians of 3 (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 5 threads | device | device vs 1 thread | device vs 5 threads | batches (entries) | seconds: snapshot / device / apply (of it the check and the sort) | first 4,096 deals (compile, upload) |
|---|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 1.336 Mdeals/s | 2.905 Mdeals/s | 1.921 Mdeals/s | 1.44x | 0.66x | 114 (1139690) | 0.00 / 0.10 / 0.11 (0.07) | 0.45 s |
| icm3_push_reg0125 | 13 | 6 | 1.531 Mdeals/s | 3.109 Mdeals/s | 2.167 Mdeals/s | 1.42x | 0.70x | 114 (1146292) | 0.00 / 0.09 / 0.11 (0.07) | 0.00 s |
| chip3_raise_bba1_top | 61 | 24 | 0.967 Mdeals/s | 2.054 Mdeals/s | 1.532 Mdeals/s | 1.58x | 0.75x | 114 (1406075) | 0.01 / 0.15 / 0.13 (0.08) | 0.46 s |
| chip6_push_bba1 | 125 | 62 | 0.498 Mdeals/s | 1.237 Mdeals/s | 1.211 Mdeals/s | 2.43x | 0.98x | 114 (2377569) | 0.01 / 0.21 / 0.15 (0.09) | 0.48 s |
| icm6_push_reg0125 | 125 | 62 | 0.610 Mdeals/s | 1.370 Mdeals/s | 1.288 Mdeals/s | 2.11x | 0.94x | 114 (2374818) | 0.00 / 0.17 / 0.09 (0.06) | 0.01 s |
| chip9_push_reg0125 | 1021 | 510 | 0.252 Mdeals/s | 0.731 Mdeals/s | 0.661 Mdeals/s | 2.62x | 0.90x | 114 (3589377) | 0.02 / 0.41 / 0.22 (0.11) | 0.45 s |
| icm9_push_bba1 | 1021 | 510 | 0.321 Mdeals/s | 0.848 Mdeals/s | 0.747 Mdeals/s | 2.33x | 0.88x | 114 (3587476) | 0.02 / 0.30 / 0.21 (0.10) | 0.02 s |
