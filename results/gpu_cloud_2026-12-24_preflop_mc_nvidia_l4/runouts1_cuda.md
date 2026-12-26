device: CubeCL cuda: NVIDIA L4; CPU threads: 5; runouts 1; spots: small

### Speed: 2000000 deals per run, medians of 3 (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 5 threads | device | device vs 1 thread | device vs 5 threads | batches (entries) | seconds: snapshot / device / apply (of it the check and the sort) | first 4,096 deals (compile, upload) |
|---|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 3.073 Mdeals/s | 3.545 Mdeals/s | 4.299 Mdeals/s | 1.40x | 1.21x | 213 (5690429) | 0.01 / 0.12 / 0.35 (0.19) | 0.49 s |
| icm3_push_reg0125 | 13 | 6 | 3.251 Mdeals/s | 4.036 Mdeals/s | 5.185 Mdeals/s | 1.60x | 1.28x | 213 (5723906) | 0.01 / 0.12 / 0.26 (0.15) | 0.00 s |
| chip3_raise_bba1_top | 61 | 24 | 1.784 Mdeals/s | 2.723 Mdeals/s | 2.887 Mdeals/s | 1.62x | 1.06x | 213 (7023468) | 0.01 / 0.31 / 0.46 (0.24) | 0.48 s |
| chip6_push_bba1 | 125 | 62 | 0.973 Mdeals/s | 1.638 Mdeals/s | 3.141 Mdeals/s | 3.23x | 1.92x | 213 (11881242) | 0.01 / 0.23 / 0.40 (0.23) | 0.44 s |
| icm6_push_reg0125 | 125 | 62 | 1.040 Mdeals/s | 1.678 Mdeals/s | 3.607 Mdeals/s | 3.47x | 2.15x | 213 (11881208) | 0.01 / 0.21 / 0.33 (0.20) | 0.00 s |
| chip9_push_reg0125 | 1021 | 510 | 0.355 Mdeals/s | 0.916 Mdeals/s | 1.756 Mdeals/s | 4.94x | 1.92x | 213 (17944223) | 0.03 / 0.46 / 0.65 (0.34) | 0.48 s |
| icm9_push_bba1 | 1021 | 510 | 0.481 Mdeals/s | 0.969 Mdeals/s | 1.194 Mdeals/s | 2.48x | 1.23x | 213 (17937771) | 0.05 / 0.53 / 1.09 (0.54) | 0.01 s |
