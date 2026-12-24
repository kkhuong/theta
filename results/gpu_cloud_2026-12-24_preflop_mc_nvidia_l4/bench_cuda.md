device: CubeCL cuda: NVIDIA L4; CPU threads: 5; runouts 8; spots: all

### Accuracy: the device's gap to 6 CPU runs against the CPU's run-to-run spread

EV gap: largest seat difference relative to the largest EV; strategy gap: busiest decisions, class-weighted total variation (max over decisions).

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 9.87e-4 | 1.35e-3 / 2.17e-3 | 0.097 | 0.097 / 0.109 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 9.20e-5 | 1.33e-4 / 2.90e-4 | 0.104 | 0.110 / 0.126 | yes |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 5.10e-4 | 8.10e-4 / 1.61e-3 | 0.209 | 0.205 / 0.230 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 8.27e-4 | 9.14e-4 / 1.49e-3 | 0.108 | 0.100 / 0.116 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 1.47e-4 | 2.17e-4 / 3.65e-4 | 0.068 | 0.070 / 0.084 | yes |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 9.53e-4 | 9.51e-4 / 1.47e-3 | 0.104 | 0.112 / 0.129 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 5.01e-4 | 5.01e-4 / 1.02e-3 | 0.152 | 0.155 / 0.176 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 8.76e-4 | 1.04e-3 / 1.78e-3 | 0.111 | 0.113 / 0.133 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 5.62e-4 | 8.15e-4 / 1.34e-3 | 0.234 | 0.240 / 0.266 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 3.60e-4 | 4.09e-4 / 8.04e-4 | 0.296 | 0.296 / 0.365 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 1.19e-3 | 1.06e-3 / 2.09e-3 | 0.140 | 0.142 / 0.170 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 4.36e-4 | 5.09e-4 / 9.11e-4 | 0.148 | 0.149 / 0.177 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 8.23e-4 | 1.11e-3 / 1.58e-3 | 0.139 | 0.132 / 0.144 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 4.77e-4 | 5.37e-4 / 7.85e-4 | 0.156 | 0.146 / 0.165 | yes |

### Speed: 2000000 deals per run, medians of 3 (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 5 threads | device | device vs 1 thread | device vs 5 threads | batches (entries) | seconds: snapshot / device / apply (of it the check and the sort) | first 4,096 deals (compile, upload) |
|---|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 1.424 Mdeals/s | 2.817 Mdeals/s | 3.476 Mdeals/s | 2.44x | 1.23x | 213 (5694478) | 0.01 / 0.24 / 0.29 (0.17) | 0.00 s |
| icm3_push_reg0125 | 13 | 6 | 1.519 Mdeals/s | 2.838 Mdeals/s | 3.505 Mdeals/s | 2.31x | 1.24x | 213 (5740035) | 0.01 / 0.24 / 0.29 (0.18) | 0.01 s |
| chip3_raise_bba1_top | 61 | 24 | 0.980 Mdeals/s | 2.190 Mdeals/s | 2.970 Mdeals/s | 3.03x | 1.36x | 213 (7029148) | 0.01 / 0.33 / 0.33 (0.17) | 0.01 s |
| chip3_push_reg0125_top | 13 | 6 | 1.560 Mdeals/s | 3.300 Mdeals/s | 3.478 Mdeals/s | 2.23x | 1.05x | 213 (5523394) | 0.01 / 0.25 / 0.43 (0.23) | 0.00 s |
| icm3_raise_bba1 | 49 | 20 | 1.072 Mdeals/s | 2.616 Mdeals/s | 3.536 Mdeals/s | 3.30x | 1.35x | 213 (6331502) | 0.01 / 0.30 / 0.42 (0.23) | 0.01 s |
| chip6_push_bba1 | 125 | 62 | 0.576 Mdeals/s | 1.287 Mdeals/s | 1.752 Mdeals/s | 3.04x | 1.36x | 213 (11878203) | 0.01 / 0.44 / 0.43 (0.26) | 0.01 s |
| icm6_push_reg0125 | 125 | 62 | 0.620 Mdeals/s | 1.360 Mdeals/s | 1.655 Mdeals/s | 2.67x | 1.22x | 213 (11886230) | 0.01 / 0.48 / 0.55 (0.34) | 0.01 s |
| chip6_push_reg0125_top | 125 | 62 | 0.597 Mdeals/s | 1.322 Mdeals/s | 1.550 Mdeals/s | 2.60x | 1.17x | 213 (11842442) | 0.01 / 0.54 / 0.64 (0.39) | 0.01 s |
| chip6_raise_bba1 | 483 | 214 | 0.395 Mdeals/s | 0.982 Mdeals/s | 1.038 Mdeals/s | 2.63x | 1.06x | 213 (13409095) | 0.03 / 0.90 / 0.98 (0.42) | 0.01 s |
| icm6_raise_reg0125 | 471 | 211 | 0.412 Mdeals/s | 1.075 Mdeals/s | 1.047 Mdeals/s | 2.54x | 0.97x | 213 (12839510) | 0.02 / 0.85 / 0.70 (0.35) | 0.02 s |
| chip9_push_reg0125 | 1021 | 510 | 0.289 Mdeals/s | 0.761 Mdeals/s | 0.896 Mdeals/s | 3.10x | 1.18x | 213 (17931025) | 0.04 / 1.02 / 1.17 (0.53) | 0.02 s |
| icm9_push_bba1 | 1021 | 510 | 0.333 Mdeals/s | 0.834 Mdeals/s | 0.960 Mdeals/s | 2.88x | 1.15x | 213 (17942360) | 0.05 / 0.92 / 1.20 (0.60) | 0.02 s |
| chip9_push_bba1_top | 1021 | 510 | 0.303 Mdeals/s | 0.751 Mdeals/s | 0.958 Mdeals/s | 3.16x | 1.28x | 213 (17911136) | 0.04 / 0.82 / 0.80 (0.40) | 0.02 s |
| icm9_push_reg0125_top | 1021 | 510 | 0.329 Mdeals/s | 0.829 Mdeals/s | 1.031 Mdeals/s | 3.14x | 1.24x | 213 (17946121) | 0.05 / 0.85 / 1.04 (0.48) | 0.02 s |

### Speed in chunks of 25000 deals, 2000000 deals per run, medians of 3

| spot | CPU 5 threads | device | device vs 5 threads |
|---|---|---|---|
| chip3_push_bba1 | 2.856 Mdeals/s | 2.889 Mdeals/s | 1.01x |
| icm3_push_reg0125 | 2.759 Mdeals/s | 3.046 Mdeals/s | 1.10x |
| chip3_raise_bba1_top | 2.097 Mdeals/s | 2.069 Mdeals/s | 0.99x |
| chip3_push_reg0125_top | 2.953 Mdeals/s | 3.521 Mdeals/s | 1.19x |
| icm3_raise_bba1 | 2.293 Mdeals/s | 2.470 Mdeals/s | 1.08x |
| chip6_push_bba1 | 1.294 Mdeals/s | 2.098 Mdeals/s | 1.62x |
| icm6_push_reg0125 | 1.368 Mdeals/s | 1.698 Mdeals/s | 1.24x |
| chip6_push_reg0125_top | 1.306 Mdeals/s | 1.543 Mdeals/s | 1.18x |
| chip6_raise_bba1 | 1.019 Mdeals/s | 0.926 Mdeals/s | 0.91x |
| icm6_raise_reg0125 | 1.024 Mdeals/s | 1.020 Mdeals/s | 1.00x |
| chip9_push_reg0125 | 0.746 Mdeals/s | 0.986 Mdeals/s | 1.32x |
| icm9_push_bba1 | 0.798 Mdeals/s | 0.858 Mdeals/s | 1.08x |
| chip9_push_bba1_top | 0.768 Mdeals/s | 0.857 Mdeals/s | 1.12x |
| icm9_push_reg0125_top | 0.810 Mdeals/s | 1.023 Mdeals/s | 1.26x |
