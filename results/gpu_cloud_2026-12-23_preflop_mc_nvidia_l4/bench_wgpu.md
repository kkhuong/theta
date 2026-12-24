device: CubeCL wgpu-vulkan: NVIDIA L4; CPU threads: 15; runouts 8; spots: all

### Accuracy: the device's gap to 6 CPU runs against the CPU's run-to-run spread

EV gap: largest seat difference relative to the largest EV; strategy gap: busiest decisions, class-weighted total variation (max over decisions).

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 1.09e-3 | 1.24e-3 / 2.18e-3 | 0.094 | 0.093 / 0.107 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 2.36e-4 | 2.32e-4 / 4.09e-4 | 0.103 | 0.108 / 0.120 | yes |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 8.66e-4 | 1.00e-3 / 1.94e-3 | 0.218 | 0.217 / 0.249 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 1.43e-3 | 1.23e-3 / 2.60e-3 | 0.092 | 0.094 / 0.112 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 2.76e-4 | 2.14e-4 / 3.67e-4 | 0.073 | 0.076 / 0.088 | yes |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 1.25e-3 | 1.36e-3 / 2.23e-3 | 0.110 | 0.115 / 0.130 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 5.52e-4 | 5.28e-4 / 9.48e-4 | 0.149 | 0.156 / 0.178 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 1.13e-3 | 9.56e-4 / 1.35e-3 | 0.102 | 0.118 / 0.141 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 7.33e-4 | 6.29e-4 / 9.83e-4 | 0.229 | 0.240 / 0.264 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 6.80e-4 | 4.86e-4 / 7.34e-4 | 0.318 | 0.327 / 0.363 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 1.10e-3 | 1.31e-3 / 1.60e-3 | 0.135 | 0.131 / 0.155 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 4.17e-4 | 5.10e-4 / 8.17e-4 | 0.157 | 0.154 / 0.186 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 9.86e-4 | 1.25e-3 / 1.83e-3 | 0.127 | 0.131 / 0.151 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 3.88e-4 | 4.88e-4 / 6.37e-4 | 0.154 | 0.143 / 0.160 | yes |

### Speed: 2000000 deals per run (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 15 threads | device | device vs 1 thread | device vs 15 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 0.906 Mdeals/s | 4.518 Mdeals/s | 1.494 Mdeals/s | 1.65x | 0.33x | 213 (5702553) | 0.02 / 0.62 / 0.70 |
| icm3_push_reg0125 | 13 | 6 | 0.945 Mdeals/s | 4.492 Mdeals/s | 1.318 Mdeals/s | 1.40x | 0.29x | 213 (5742496) | 0.02 / 0.80 / 0.70 |
| chip3_raise_bba1_top | 61 | 24 | 0.624 Mdeals/s | 3.519 Mdeals/s | 1.010 Mdeals/s | 1.62x | 0.29x | 213 (7041886) | 0.02 / 1.01 / 0.94 |
| chip3_push_reg0125_top | 13 | 6 | 0.990 Mdeals/s | 4.578 Mdeals/s | 1.427 Mdeals/s | 1.44x | 0.31x | 213 (5523884) | 0.02 / 0.72 / 0.66 |
| icm3_raise_bba1 | 49 | 20 | 0.698 Mdeals/s | 3.747 Mdeals/s | 1.170 Mdeals/s | 1.68x | 0.31x | 213 (6330188) | 0.03 / 0.87 / 0.81 |
| chip6_push_bba1 | 125 | 62 | 0.373 Mdeals/s | 2.148 Mdeals/s | 0.695 Mdeals/s | 1.86x | 0.32x | 213 (11881555) | 0.03 / 1.49 / 1.36 |
| icm6_push_reg0125 | 125 | 62 | 0.418 Mdeals/s | 2.229 Mdeals/s | 0.731 Mdeals/s | 1.75x | 0.33x | 213 (11889661) | 0.03 / 1.35 / 1.36 |
| chip6_push_reg0125_top | 125 | 62 | 0.388 Mdeals/s | 2.177 Mdeals/s | 0.712 Mdeals/s | 1.84x | 0.33x | 213 (11840000) | 0.03 / 1.45 / 1.33 |
| chip6_raise_bba1 | 483 | 214 | 0.268 Mdeals/s | 1.715 Mdeals/s | 0.469 Mdeals/s | 1.75x | 0.27x | 213 (13431983) | 0.05 / 2.23 / 1.99 |
| icm6_raise_reg0125 | 471 | 211 | 0.279 Mdeals/s | 1.766 Mdeals/s | 0.464 Mdeals/s | 1.66x | 0.26x | 213 (12859277) | 0.05 / 2.08 / 2.18 |
| chip9_push_reg0125 | 1021 | 510 | 0.204 Mdeals/s | 1.273 Mdeals/s | 0.383 Mdeals/s | 1.87x | 0.30x | 213 (17932417) | 0.07 / 2.64 / 2.52 |
| icm9_push_bba1 | 1021 | 510 | 0.232 Mdeals/s | 1.344 Mdeals/s | 0.440 Mdeals/s | 1.90x | 0.33x | 213 (17944916) | 0.07 / 2.21 / 2.27 |
| chip9_push_bba1_top | 1021 | 510 | 0.212 Mdeals/s | 1.284 Mdeals/s | 0.393 Mdeals/s | 1.86x | 0.31x | 213 (17915162) | 0.07 / 2.57 / 2.46 |
| icm9_push_reg0125_top | 1021 | 510 | 0.232 Mdeals/s | 1.357 Mdeals/s | 0.435 Mdeals/s | 1.88x | 0.32x | 213 (17949774) | 0.07 / 2.22 / 2.32 |
