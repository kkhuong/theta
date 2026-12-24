device: CubeCL wgpu-vulkan: llvmpipe (LLVM 20.1.2, 256 bits); CPU threads: 4; runouts 8; spots: all

### Accuracy: the device's gap to 6 CPU runs against the CPU's run-to-run spread

EV gap: largest seat difference relative to the largest EV; strategy gap: busiest decisions, class-weighted total variation (max over decisions).

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 1.74e-3 | 1.36e-3 / 2.20e-3 | 0.095 | 0.100 / 0.124 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 2.77e-4 | 1.76e-4 / 3.55e-4 | 0.112 | 0.113 / 0.127 | yes |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 8.18e-4 | 8.01e-4 / 1.56e-3 | 0.228 | 0.220 / 0.255 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 8.17e-4 | 7.18e-4 / 1.25e-3 | 0.097 | 0.096 / 0.107 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 2.72e-4 | 1.48e-4 / 2.41e-4 | 0.074 | 0.067 / 0.078 | NO |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 7.54e-4 | 1.15e-3 / 1.60e-3 | 0.103 | 0.108 / 0.124 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 5.66e-4 | 5.31e-4 / 8.92e-4 | 0.158 | 0.162 / 0.177 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 1.28e-3 | 1.33e-3 / 2.44e-3 | 0.102 | 0.109 / 0.136 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 6.47e-4 | 8.16e-4 / 1.24e-3 | 0.219 | 0.229 / 0.248 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 5.89e-4 | 4.51e-4 / 7.49e-4 | 0.251 | 0.205 / 0.320 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 9.49e-4 | 1.13e-3 / 1.74e-3 | 0.137 | 0.138 / 0.162 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 3.46e-4 | 4.16e-4 / 6.73e-4 | 0.144 | 0.144 / 0.164 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 9.96e-4 | 1.09e-3 / 1.52e-3 | 0.132 | 0.124 / 0.145 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 4.08e-4 | 4.96e-4 / 7.89e-4 | 0.155 | 0.144 / 0.162 | yes |

