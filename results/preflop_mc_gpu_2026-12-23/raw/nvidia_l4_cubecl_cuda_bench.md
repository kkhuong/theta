device: CubeCL cuda: NVIDIA L4; CPU threads: 15; runouts 8; spots: all

### Accuracy: the device's gap to 6 CPU runs against the CPU's run-to-run spread

EV gap: largest seat difference relative to the largest EV; strategy gap: busiest decisions, class-weighted total variation (max over decisions).

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 9.74e-4 | 8.70e-4 / 1.54e-3 | 0.101 | 0.099 / 0.115 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 3.21e-4 | 1.39e-4 / 3.05e-4 | 0.109 | 0.115 / 0.137 | NO |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 6.38e-4 | 4.83e-4 / 9.26e-4 | 0.228 | 0.230 / 0.256 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 1.07e-3 | 1.11e-3 / 1.97e-3 | 0.102 | 0.103 / 0.122 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 2.87e-4 | 1.17e-4 / 1.67e-4 | 0.068 | 0.070 / 0.087 | NO |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 9.38e-4 | 9.32e-4 / 1.57e-3 | 0.105 | 0.104 / 0.124 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 4.99e-4 | 4.29e-4 / 7.58e-4 | 0.147 | 0.149 / 0.165 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 1.30e-3 | 1.15e-3 / 1.94e-3 | 0.112 | 0.131 / 0.147 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 7.79e-4 | 7.09e-4 / 1.19e-3 | 0.232 | 0.247 / 0.265 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 5.74e-4 | 4.36e-4 / 8.00e-4 | 0.332 | 0.333 / 0.355 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 1.03e-3 | 1.36e-3 / 2.03e-3 | 0.129 | 0.133 / 0.145 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 4.57e-4 | 5.38e-4 / 8.69e-4 | 0.144 | 0.153 / 0.181 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 1.45e-3 | 1.57e-3 / 2.44e-3 | 0.131 | 0.138 / 0.154 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 4.26e-4 | 3.98e-4 / 5.57e-4 | 0.165 | 0.154 / 0.168 | yes |

### Speed: 2000000 deals per run (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 15 threads | device | device vs 1 thread | device vs 15 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 0.906 Mdeals/s | 4.527 Mdeals/s | 2.248 Mdeals/s | 2.48x | 0.50x | 213 (5702553) | 0.02 / 0.23 / 0.64 |
| icm3_push_reg0125 | 13 | 6 | 0.955 Mdeals/s | 4.455 Mdeals/s | 2.585 Mdeals/s | 2.71x | 0.58x | 213 (5742496) | 0.02 / 0.22 / 0.54 |
| chip3_raise_bba1_top | 61 | 24 | 0.628 Mdeals/s | 3.485 Mdeals/s | 1.309 Mdeals/s | 2.09x | 0.38x | 213 (7041886) | 0.02 / 0.40 / 1.10 |
| chip3_push_reg0125_top | 13 | 6 | 0.992 Mdeals/s | 4.549 Mdeals/s | 2.248 Mdeals/s | 2.27x | 0.49x | 213 (5523884) | 0.02 / 0.22 / 0.65 |
| icm3_raise_bba1 | 49 | 20 | 0.698 Mdeals/s | 3.904 Mdeals/s | 1.688 Mdeals/s | 2.42x | 0.43x | 213 (6330188) | 0.02 / 0.31 / 0.85 |
| chip6_push_bba1 | 125 | 62 | 0.375 Mdeals/s | 2.096 Mdeals/s | 1.452 Mdeals/s | 3.88x | 0.69x | 213 (11881555) | 0.03 / 0.51 / 0.84 |
| icm6_push_reg0125 | 125 | 62 | 0.417 Mdeals/s | 2.241 Mdeals/s | 1.548 Mdeals/s | 3.71x | 0.69x | 213 (11889661) | 0.02 / 0.48 / 0.79 |
| chip6_push_reg0125_top | 125 | 62 | 0.390 Mdeals/s | 2.193 Mdeals/s | 1.504 Mdeals/s | 3.86x | 0.69x | 213 (11840000) | 0.02 / 0.51 / 0.80 |
| chip6_raise_bba1 | 483 | 214 | 0.268 Mdeals/s | 1.745 Mdeals/s | 0.700 Mdeals/s | 2.61x | 0.40x | 213 (13431983) | 0.04 / 0.91 / 1.91 |
| icm6_raise_reg0125 | 471 | 211 | 0.278 Mdeals/s | 1.783 Mdeals/s | 0.716 Mdeals/s | 2.58x | 0.40x | 213 (12859277) | 0.04 / 0.85 / 1.90 |
| chip9_push_reg0125 | 1021 | 510 | 0.206 Mdeals/s | 1.318 Mdeals/s | 0.690 Mdeals/s | 3.35x | 0.52x | 213 (17932417) | 0.05 / 0.94 / 1.90 |
| icm9_push_bba1 | 1021 | 510 | 0.232 Mdeals/s | 1.368 Mdeals/s | 0.859 Mdeals/s | 3.70x | 0.63x | 213 (17944916) | 0.05 / 0.85 / 1.43 |
| chip9_push_bba1_top | 1021 | 510 | 0.211 Mdeals/s | 1.300 Mdeals/s | 0.694 Mdeals/s | 3.28x | 0.53x | 213 (17915162) | 0.05 / 0.93 / 1.90 |
| icm9_push_reg0125_top | 1021 | 510 | 0.230 Mdeals/s | 1.343 Mdeals/s | 0.863 Mdeals/s | 3.75x | 0.64x | 213 (17949774) | 0.05 / 0.87 / 1.39 |
