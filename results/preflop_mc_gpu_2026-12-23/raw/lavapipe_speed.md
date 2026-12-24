device: CubeCL wgpu-vulkan: llvmpipe (LLVM 20.1.2, 256 bits); CPU threads: 4; runouts 8; spots: small

### Speed: 400000 deals per run (first run of the device compiles the kernel and is not timed)

| spot | nodes | decisions | CPU 1 thread | CPU 4 threads | device | device vs 1 thread | device vs 4 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 1.130 Mdeals/s | 1.863 Mdeals/s | 0.228 Mdeals/s | 0.20x | 0.12x | 114 (1139826) | 0.01 / 1.64 / 0.10 |
| icm3_push_reg0125 | 13 | 6 | 1.244 Mdeals/s | 1.782 Mdeals/s | 0.234 Mdeals/s | 0.19x | 0.13x | 114 (1145737) | 0.01 / 1.60 / 0.10 |
| chip3_raise_bba1_top | 61 | 24 | 0.799 Mdeals/s | 1.273 Mdeals/s | 0.156 Mdeals/s | 0.20x | 0.12x | 114 (1413341) | 0.02 / 2.40 / 0.14 |
| chip6_push_bba1 | 125 | 62 | 0.377 Mdeals/s | 0.677 Mdeals/s | 0.096 Mdeals/s | 0.25x | 0.14x | 114 (2377516) | 0.02 / 3.92 / 0.23 |
| icm6_push_reg0125 | 125 | 62 | 0.538 Mdeals/s | 0.725 Mdeals/s | 0.120 Mdeals/s | 0.22x | 0.17x | 114 (2374895) | 0.02 / 3.10 / 0.20 |
| chip9_push_reg0125 | 1021 | 510 | 0.151 Mdeals/s | 0.361 Mdeals/s | 0.063 Mdeals/s | 0.42x | 0.18x | 114 (3588037) | 0.07 / 5.91 / 0.34 |
| icm9_push_bba1 | 1021 | 510 | 0.225 Mdeals/s | 0.472 Mdeals/s | 0.071 Mdeals/s | 0.31x | 0.15x | 114 (3586049) | 0.11 / 5.15 / 0.39 |
