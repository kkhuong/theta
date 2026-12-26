device: CubeCL cuda: NVIDIA L4; CPU threads: 5; runouts 8; spots: all

### Accuracy: the device's gap to 6 CPU runs against the CPU's run-to-run spread

EV gap: largest seat difference relative to the largest EV; strategy gap: busiest decisions, class-weighted total variation (max over decisions).

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 1.14e-3 | 1.53e-3 / 2.51e-3 | 0.096 | 0.094 / 0.106 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 2.09e-4 | 3.18e-4 / 6.66e-4 | 0.102 | 0.111 / 0.135 | yes |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 4.86e-4 | 7.00e-4 / 1.21e-3 | 0.206 | 0.219 / 0.242 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 6.41e-4 | 9.98e-4 / 2.24e-3 | 0.104 | 0.099 / 0.116 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 1.34e-4 | 2.02e-4 / 3.98e-4 | 0.064 | 0.070 / 0.085 | yes |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 1.27e-3 | 1.21e-3 / 1.81e-3 | 0.098 | 0.107 / 0.129 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 4.39e-4 | 5.26e-4 / 8.46e-4 | 0.155 | 0.151 / 0.167 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 9.96e-4 | 1.24e-3 / 2.11e-3 | 0.105 | 0.116 / 0.124 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 4.26e-4 | 6.25e-4 / 9.27e-4 | 0.228 | 0.242 / 0.266 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 4.69e-4 | 4.62e-4 / 8.58e-4 | 0.324 | 0.339 / 0.366 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 1.29e-3 | 1.51e-3 / 2.56e-3 | 0.141 | 0.132 / 0.147 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 5.29e-4 | 4.99e-4 / 6.91e-4 | 0.151 | 0.142 / 0.156 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 1.02e-3 | 9.62e-4 / 1.39e-3 | 0.130 | 0.118 / 0.143 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 3.49e-4 | 3.54e-4 / 5.97e-4 | 0.151 | 0.142 / 0.158 | yes |

### Speed: 2000000 deals per run, medians of 3 (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 5 threads | device | device vs 1 thread | device vs 5 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 1.407 Mdeals/s | 3.000 Mdeals/s | 3.066 Mdeals/s | 2.18x | 1.02x | 213 (5694478) | 0.01 / 0.21 / 0.35 |
| icm3_push_reg0125 | 13 | 6 | 1.529 Mdeals/s | 3.280 Mdeals/s | 3.009 Mdeals/s | 1.97x | 0.92x | 213 (5740035) | 0.01 / 0.23 / 0.43 |
| chip3_raise_bba1_top | 61 | 24 | 0.992 Mdeals/s | 2.246 Mdeals/s | 1.914 Mdeals/s | 1.93x | 0.85x | 213 (7029148) | 0.01 / 0.47 / 0.59 |
| chip3_push_reg0125_top | 13 | 6 | 1.596 Mdeals/s | 3.152 Mdeals/s | 3.053 Mdeals/s | 1.91x | 0.97x | 213 (5523394) | 0.01 / 0.25 / 0.40 |
| icm3_raise_bba1 | 49 | 20 | 1.097 Mdeals/s | 2.547 Mdeals/s | 2.233 Mdeals/s | 2.04x | 0.88x | 213 (6331502) | 0.01 / 0.38 / 0.52 |
| chip6_push_bba1 | 125 | 62 | 0.578 Mdeals/s | 1.358 Mdeals/s | 1.638 Mdeals/s | 2.84x | 1.21x | 213 (11878203) | 0.02 / 0.60 / 0.68 |
| icm6_push_reg0125 | 125 | 62 | 0.644 Mdeals/s | 1.358 Mdeals/s | 1.701 Mdeals/s | 2.64x | 1.25x | 213 (11886230) | 0.01 / 0.55 / 0.58 |
| chip6_push_reg0125_top | 125 | 62 | 0.597 Mdeals/s | 1.311 Mdeals/s | 1.828 Mdeals/s | 3.06x | 1.39x | 213 (11842442) | 0.01 / 0.52 / 0.56 |
| chip6_raise_bba1 | 483 | 214 | 0.398 Mdeals/s | 1.060 Mdeals/s | 0.953 Mdeals/s | 2.40x | 0.90x | 213 (13409095) | 0.03 / 1.00 / 1.11 |
| icm6_raise_reg0125 | 471 | 211 | 0.416 Mdeals/s | 1.088 Mdeals/s | 1.007 Mdeals/s | 2.42x | 0.93x | 213 (12839510) | 0.03 / 0.94 / 1.02 |
| chip9_push_reg0125 | 1021 | 510 | 0.291 Mdeals/s | 0.768 Mdeals/s | 0.864 Mdeals/s | 2.96x | 1.12x | 213 (17931025) | 0.05 / 1.01 / 1.16 |
| icm9_push_bba1 | 1021 | 510 | 0.342 Mdeals/s | 0.847 Mdeals/s | 0.934 Mdeals/s | 2.73x | 1.10x | 213 (17942360) | 0.05 / 0.93 / 1.16 |
| chip9_push_bba1_top | 1021 | 510 | 0.299 Mdeals/s | 0.788 Mdeals/s | 0.904 Mdeals/s | 3.02x | 1.15x | 213 (17911136) | 0.05 / 0.94 / 1.09 |
| icm9_push_reg0125_top | 1021 | 510 | 0.336 Mdeals/s | 0.838 Mdeals/s | 0.932 Mdeals/s | 2.77x | 1.11x | 213 (17946121) | 0.05 / 0.90 / 1.26 |

### Speed in chunks of 25000 deals, 2000000 deals per run, medians of 3

| spot | CPU 5 threads | device | device vs 5 threads |
|---|---|---|---|
| chip3_push_bba1 | 2.763 Mdeals/s | 2.709 Mdeals/s | 0.98x |
| icm3_push_reg0125 | 2.779 Mdeals/s | 2.854 Mdeals/s | 1.03x |
| chip3_raise_bba1_top | 2.023 Mdeals/s | 2.241 Mdeals/s | 1.11x |
| chip3_push_reg0125_top | 2.817 Mdeals/s | 3.585 Mdeals/s | 1.27x |
| icm3_raise_bba1 | 2.473 Mdeals/s | 2.332 Mdeals/s | 0.94x |
| chip6_push_bba1 | 1.304 Mdeals/s | 1.899 Mdeals/s | 1.46x |
| icm6_push_reg0125 | 1.423 Mdeals/s | 1.633 Mdeals/s | 1.15x |
| chip6_push_reg0125_top | 1.289 Mdeals/s | 1.870 Mdeals/s | 1.45x |
| chip6_raise_bba1 | 0.958 Mdeals/s | 0.899 Mdeals/s | 0.94x |
| icm6_raise_reg0125 | 0.989 Mdeals/s | 0.951 Mdeals/s | 0.96x |
| chip9_push_reg0125 | 0.748 Mdeals/s | 0.955 Mdeals/s | 1.28x |
| icm9_push_bba1 | 0.758 Mdeals/s | 0.961 Mdeals/s | 1.27x |
| chip9_push_bba1_top | 0.756 Mdeals/s | 0.965 Mdeals/s | 1.28x |
| icm9_push_reg0125_top | 0.763 Mdeals/s | 0.921 Mdeals/s | 1.21x |
