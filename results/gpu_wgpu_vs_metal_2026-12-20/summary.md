## Speed: ms per iteration (median of the repeats; first iteration excluded on the GPU paths)

| case | cpu | metal_sub | metal_bf | wgpu | wgpu_safe | wgpu_unchk | wgpu_safe_unchk | wgpu / best Metal | wgpu_safe / best Metal |
|---|---|---|---|---|---|---|---|---|---|
| river_polar 5000 plain f32 | 0.0012 | 0.1222 | 0.0548 | 0.0519 | 0.0534 | 0.0406 | 0.0435 | 0.95 | 0.98 |
| river_polar 5000 icm f32 | 0.0015 | 0.1191 | 0.0547 | 0.0523 | 0.0550 | 0.0415 | 0.0450 | 0.96 | 1.01 |
| river_polar 5000 plain li | 0.0018 | 0.1242 | 0.0570 | 0.0493 | 0.0512 | 0.0399 | 0.0423 | 0.86 | 0.90 |
| river 1000 plain f32 | 0.0616 | 0.0612 | 0.1114 | 0.1121 | 0.1153 | 0.0927 | 0.0961 | 1.83 | 1.89 |
| river 1000 icm f32 | 0.0615 | 0.0842 | 0.1100 | 0.1116 | 0.1148 | 0.0932 | 0.0958 | 1.33 | 1.36 |
| river 1000 plain li | 0.0652 | 0.0579 | 0.1114 | 0.1093 | 0.1116 | 0.0894 | 0.0927 | 1.89 | 1.93 |
| river_big 300 plain f32 | 0.2654 | 0.1428 | 0.1671 | 0.2863 | 0.2896 | 0.2386 | 0.2387 | 2.00 | 2.03 |
| river_big 300 icm f32 | 0.2756 | 0.1427 | 0.1633 | 0.2860 | 0.2880 | 0.2348 | 0.2390 | 2.00 | 2.02 |
| river_big 300 plain li | 0.2985 | 0.1333 | 0.1646 | 0.2803 | 0.2825 | 0.2279 | 0.2280 | 2.10 | 2.12 |
| river_wide 300 plain f32 | 0.2030 | 0.1509 | 0.2604 | 0.2257 | 0.2349 | 0.1418 | 0.1517 | 1.50 | 1.56 |
| river_wide 300 icm f32 | 0.2029 | 0.1379 | 0.2608 | 0.2257 | 0.2344 | 0.1421 | 0.1506 | 1.64 | 1.70 |
| river_wide 300 plain li | 0.2190 | 0.0994 | 0.2612 | 0.2171 | 0.2220 | 0.1358 | 0.1438 | 2.18 | 2.23 |
| turn 200 plain f32 | 2.2366 | 2.9908 | 3.7847 | 7.5658 | 7.6490 | 6.3698 | 6.4180 | 2.53 | 2.56 |
| turn 200 icm f32 | 2.3919 | 3.0351 | 3.8224 | 7.6944 | 7.7581 | 6.4804 | 6.5343 | 2.54 | 2.56 |
| turn 200 plain li | 2.3055 | 2.6768 | 3.6616 | 7.2554 | 7.4031 | 6.0037 | 6.1445 | 2.71 | 2.77 |
| flop 20 plain f32 | 55.8944 | 130.6243 | 96.9560 | 174.9406 | 179.5892 | 154.1725 | 147.1042 | 1.80 | 1.85 |
| flop 20 plain li | 55.0740 | 123.8225 | 93.0012 | 173.7330 | 175.2050 | 135.9911 | 139.8006 | 1.87 | 1.88 |
| river 1000 plain compact | 0.0993 | 0.0927 | 0.1565 | refused |  |  |  | - | - |
|  ↳ wgpu refused: the subtree kernel has f32 storage only (16-bit and compact storage run on the CPU) | | | | | | | | | |
| turn 200 plain compact | 3.1505 | 3.1194 | 3.8553 | refused |  |  |  | - | - |
|  ↳ wgpu refused: the subtree kernel has f32 storage only (16-bit and compact storage run on the CPU) | | | | | | | | | |
| flop 20 plain compact | 70.6442 | 153.0537 | 95.5645 | refused |  |  |  | - | - |
|  ↳ wgpu refused: the subtree kernel has f32 storage only (16-bit and compact storage run on the CPU) | | | | | | | | | |
| river 1000 exact f32 | 3.1058 | refused | 0.2575 | refused |  |  |  | - | - |
|  ↳ metal_sub refused: the subtree kernel has no bunching yet | | | | | | | | | |
|  ↳ wgpu refused: the subtree kernel has no bunching yet | | | | | | | | | |
| turn 200 exact f32 | 104.9146 | refused | 25.4186 | refused |  |  |  | - | - |
|  ↳ metal_sub refused: the subtree kernel has no bunching yet | | | | | | | | | |
|  ↳ wgpu refused: the subtree kernel has no bunching yet | | | | | | | | | |

## Accuracy: mean exploitability (% pot) and OOP EV after the same iterations (last repeat)

| case | CPU gain | metal_sub | metal_bf | wgpu (fast math) | wgpu_safe | CPU EV OOP | metal_sub | metal_bf | wgpu | wgpu_safe |
|---|---|---|---|---|---|---|---|---|---|---|
| river_polar 5000 plain f32 | 0.00460 | 0.00461 | 0.00459 | 0.00462 | 0.00461 | 64.286 | 64.286 | 64.286 | 64.286 | 64.286 |
| river_polar 5000 icm f32 | 0.00021 | 0.00021 | 0.00020 | 0.00012 | 0.00021 | 27.495 | 27.495 | 27.495 | 27.495 | 27.495 |
| river_polar 5000 plain li | 0.74368 | 0.73892 | 0.73785 | 0.72797 | 0.73629 | 64.309 | 64.309 | 64.309 | 64.307 | 64.308 |
| river 1000 plain f32 | 0.00160 | 0.00159 | 0.00160 | 0.00158 | 0.00158 | 378.659 | 378.659 | 378.659 | 378.659 | 378.659 |
| river 1000 icm f32 | 0.00001 | 0.00001 | 0.00001 | 0.00001 | 0.00001 | 34.786 | 34.786 | 34.786 | 34.786 | 34.786 |
| river 1000 plain li | 0.00649 | 0.00627 | 0.00527 | 0.00719 | 0.00716 | 378.660 | 378.660 | 378.661 | 378.659 | 378.661 |
| river_big 300 plain f32 | 0.04166 | 0.04167 | 0.04165 | 0.04165 | 0.04165 | 377.893 | 377.893 | 377.893 | 377.893 | 377.893 |
| river_big 300 icm f32 | 0.00022 | 0.00021 | 0.00022 | 0.00022 | 0.00015 | 34.780 | 34.780 | 34.780 | 34.780 | 34.780 |
| river_big 300 plain li | 0.07077 | 0.07651 | 0.07388 | 0.08492 | 0.06960 | 377.861 | 377.853 | 377.851 | 377.865 | 377.848 |
| river_wide 300 plain f32 | 0.03146 | 0.03146 | 0.03146 | 0.03146 | 0.03146 | 467.866 | 467.866 | 467.866 | 467.866 | 467.866 |
| river_wide 300 icm f32 | 0.00009 | 0.00009 | 0.00009 | 0.00009 | 0.00009 | 35.054 | 35.054 | 35.054 | 35.054 | 35.054 |
| river_wide 300 plain li | 0.04754 | 0.04774 | 0.04693 | 0.04670 | 0.04682 | 467.898 | 467.898 | 467.898 | 467.898 | 467.898 |
| turn 200 plain f32 | 0.10561 | 0.11391 | 0.11124 | 0.11365 | 0.11036 | 321.616 | 321.584 | 321.593 | 321.600 | 321.593 |
| turn 200 icm f32 | 0.00039 | 0.00050 | 0.00038 | 0.00040 | 0.00041 | 34.522 | 34.521 | 34.522 | 34.522 | 34.522 |
| turn 200 plain li | 0.17269 | 0.18765 | 0.19740 | 0.16941 | 0.19598 | 321.687 | 321.687 | 321.687 | 321.692 | 321.686 |
| flop 20 plain f32 | 4.63336 | 4.63785 | 4.62941 | 4.62660 | 4.62207 | 268.732 | 268.763 | 268.749 | 268.756 | 268.752 |
| flop 20 plain li | 7.36472 | 6.83535 | 6.71852 | 7.19241 | 7.26621 | 260.370 | 260.791 | 260.832 | 260.362 | 260.662 |
| river 1000 plain compact | 0.01580 | 0.01543 | 0.01149 | - | - | 378.660 | 378.660 | 378.662 | - | - |
| turn 200 plain compact | 0.18957 | 0.17577 | 0.22656 | - | - | 321.680 | 321.697 | 321.640 | - | - |
| flop 20 plain compact | 7.01203 | 6.93560 | 7.18776 | - | - | 260.755 | 260.979 | 260.893 | - | - |
| river 1000 exact f32 | 0.00299 | - | 0.00299 | - | - | 383.746 | - | 383.746 | - | - |
| turn 200 exact f32 | 0.11469 | - | 0.11650 | - | - | 332.291 | - | 332.290 | - | - |

## Setup, sync and memory (medians; memory from the single-build pass)

| case | path | cold build ms | warm build ms | 1st iter ms | sync ms | finish ms | GPU KB | peak RSS MB | peak footprint MB |
|---|---|---|---|---|---|---|---|---|---|
| river_polar 5000 plain f32 | cpu | - | - | 0.02 | - | - | 0 | 7 | 2 |
| river_polar 5000 plain f32 | metal_sub | 21.3 | 0.57 | 2.60 | 0.000 | 0.00 | 2 | 33 | 84 |
| river_polar 5000 plain f32 | metal_bf | 21.4 | 0.67 | 2.21 | 0.000 | 0.07 | 1 | 88 | 139 |
| river_polar 5000 plain f32 | wgpu | 22.9 | 0.13 | 2.89 | 0.356 | 0.31 | 66 | 95 | 172 |
| river_polar 5000 plain f32 | wgpu_safe | 23.3 | 0.15 | 2.60 | 0.328 | 0.33 | 66 | 98 | 175 |
| river_polar 5000 icm f32 | cpu | - | - | 0.02 | - | - | 0 | 7 | 2 |
| river_polar 5000 icm f32 | metal_sub | 20.2 | 0.54 | 2.24 | 0.000 | 0.00 | 2 | 33 | 84 |
| river_polar 5000 icm f32 | metal_bf | 20.9 | 0.65 | 2.12 | 0.000 | 0.07 | 1 | 88 | 139 |
| river_polar 5000 icm f32 | wgpu | 22.4 | 0.13 | 2.63 | 0.353 | 0.35 | 66 | 95 | 172 |
| river_polar 5000 icm f32 | wgpu_safe | 23.2 | 0.13 | 2.62 | 0.347 | 0.35 | 66 | 98 | 175 |
| river_polar 5000 plain li | cpu | - | - | 0.02 | - | - | 0 | 7 | 2 |
| river_polar 5000 plain li | metal_sub | 21.0 | 0.53 | 2.25 | 0.000 | 0.00 | 1 | 32 | 83 |
| river_polar 5000 plain li | metal_bf | 20.4 | 0.93 | 2.18 | 0.000 | 0.07 | 1 | 87 | 138 |
| river_polar 5000 plain li | wgpu | 22.8 | 0.13 | 2.59 | 0.186 | 0.17 | 66 | 95 | 171 |
| river_polar 5000 plain li | wgpu_safe | 22.5 | 0.12 | 2.86 | 0.196 | 0.18 | 66 | 96 | 174 |
| river 1000 plain f32 | cpu | - | - | 0.09 | - | - | 0 | 8 | 3 |
| river 1000 plain f32 | metal_sub | 20.6 | 0.72 | 2.18 | 0.000 | 0.81 | 60 | 21 | 71 |
| river 1000 plain f32 | metal_bf | 21.2 | 0.69 | 2.27 | 0.000 | 1.60 | 128 | 34 | 84 |
| river 1000 plain f32 | wgpu | 23.1 | 0.38 | 2.57 | 0.388 | 0.38 | 212 | 39 | 168 |
| river 1000 plain f32 | wgpu_safe | 23.3 | 0.38 | 2.74 | 0.422 | 0.40 | 212 | 40 | 168 |
| river 1000 icm f32 | cpu | - | - | 0.10 | - | - | 0 | 8 | 3 |
| river 1000 icm f32 | metal_sub | 20.0 | 0.73 | 2.31 | 0.000 | 0.81 | 60 | 21 | 71 |
| river 1000 icm f32 | metal_bf | 20.3 | 0.62 | 2.17 | 0.000 | 1.59 | 128 | 34 | 84 |
| river 1000 icm f32 | wgpu | 23.1 | 0.38 | 2.61 | 0.390 | 0.37 | 212 | 39 | 168 |
| river 1000 icm f32 | wgpu_safe | 22.7 | 0.37 | 2.57 | 0.396 | 0.39 | 212 | 40 | 168 |
| river 1000 plain li | cpu | - | - | 0.10 | - | - | 0 | 8 | 3 |
| river 1000 plain li | metal_sub | 20.2 | 0.72 | 2.22 | 0.000 | 0.79 | 60 | 21 | 71 |
| river 1000 plain li | metal_bf | 20.8 | 0.81 | 2.23 | 0.000 | 1.59 | 129 | 34 | 84 |
| river 1000 plain li | wgpu | 23.7 | 0.36 | 2.57 | 0.212 | 0.20 | 168 | 39 | 168 |
| river 1000 plain li | wgpu_safe | 23.6 | 0.36 | 2.60 | 0.215 | 0.21 | 168 | 40 | 168 |
| river_big 300 plain f32 | cpu | - | - | 0.31 | - | - | 0 | 8 | 3 |
| river_big 300 plain f32 | metal_sub | 25.9 | 1.35 | 2.29 | 0.001 | 0.63 | 78 | 18 | 69 |
| river_big 300 plain f32 | metal_bf | 20.5 | 0.73 | 2.28 | 0.001 | 0.97 | 546 | 24 | 74 |
| river_big 300 plain f32 | wgpu | 24.4 | 1.03 | 2.85 | 0.431 | 0.44 | 527 | 29 | 168 |
| river_big 300 plain f32 | wgpu_safe | 25.4 | 1.08 | 2.88 | 0.421 | 0.43 | 527 | 31 | 168 |
| river_big 300 icm f32 | cpu | - | - | 0.33 | - | - | 0 | 8 | 3 |
| river_big 300 icm f32 | metal_sub | 20.7 | 1.30 | 2.28 | 0.001 | 0.63 | 78 | 19 | 69 |
| river_big 300 icm f32 | metal_bf | 19.8 | 0.72 | 2.27 | 0.001 | 0.95 | 546 | 23 | 74 |
| river_big 300 icm f32 | wgpu | 24.2 | 1.06 | 2.95 | 0.406 | 0.39 | 527 | 29 | 168 |
| river_big 300 icm f32 | wgpu_safe | 23.8 | 1.06 | 2.74 | 0.436 | 0.44 | 527 | 29 | 168 |
| river_big 300 plain li | cpu | - | - | 0.35 | - | - | 0 | 8 | 3 |
| river_big 300 plain li | metal_sub | 21.5 | 1.34 | 2.31 | 0.001 | 0.64 | 78 | 18 | 68 |
| river_big 300 plain li | metal_bf | 20.4 | 0.84 | 2.33 | 0.001 | 0.95 | 547 | 24 | 74 |
| river_big 300 plain li | wgpu | 24.7 | 1.00 | 2.83 | 0.251 | 0.27 | 335 | 28 | 168 |
| river_big 300 plain li | wgpu_safe | 24.4 | 1.00 | 2.81 | 0.229 | 0.23 | 335 | 29 | 168 |
| river_wide 300 plain f32 | cpu | - | - | 0.19 | - | - | 0 | 8 | 3 |
| river_wide 300 plain f32 | metal_sub | 20.9 | 0.90 | 2.55 | 0.000 | 0.61 | 175 | 18 | 68 |
| river_wide 300 plain f32 | metal_bf | 20.6 | 0.71 | 2.36 | 0.000 | 0.90 | 377 | 23 | 73 |
| river_wide 300 plain f32 | wgpu | 23.3 | 0.56 | 2.93 | 0.446 | 0.43 | 510 | 29 | 168 |
| river_wide 300 plain f32 | wgpu_safe | 23.4 | 0.55 | 2.89 | 0.440 | 0.41 | 510 | 29 | 168 |
| river_wide 300 icm f32 | cpu | - | - | 0.22 | - | - | 0 | 8 | 3 |
| river_wide 300 icm f32 | metal_sub | 20.4 | 0.90 | 2.53 | 0.000 | 0.61 | 175 | 18 | 68 |
| river_wide 300 icm f32 | metal_bf | 19.8 | 0.73 | 2.44 | 0.000 | 0.90 | 377 | 23 | 72 |
| river_wide 300 icm f32 | wgpu | 23.2 | 0.56 | 2.89 | 0.416 | 0.42 | 510 | 29 | 168 |
| river_wide 300 icm f32 | wgpu_safe | 22.4 | 0.54 | 3.34 | 0.411 | 0.41 | 510 | 29 | 168 |
| river_wide 300 plain li | cpu | - | - | 0.22 | - | - | 0 | 8 | 3 |
| river_wide 300 plain li | metal_sub | 20.4 | 0.91 | 2.22 | 0.000 | 0.62 | 175 | 18 | 69 |
| river_wide 300 plain li | metal_bf | 20.3 | 0.86 | 2.44 | 0.000 | 0.93 | 377 | 23 | 73 |
| river_wide 300 plain li | wgpu | 23.8 | 0.52 | 2.86 | 0.221 | 0.22 | 375 | 28 | 168 |
| river_wide 300 plain li | wgpu_safe | 24.2 | 0.53 | 2.93 | 0.224 | 0.23 | 375 | 29 | 168 |
| turn 200 plain f32 | cpu | - | - | 2.18 | - | - | 0 | 34 | 28 |
| turn 200 plain f32 | metal_sub | 25.0 | 5.16 | 5.08 | 0.017 | 0.64 | 1815 | 34 | 73 |
| turn 200 plain f32 | metal_bf | 23.6 | 3.40 | 6.41 | 0.059 | 1.16 | 29625 | 63 | 106 |
| turn 200 plain f32 | wgpu | 35.5 | 7.99 | 9.32 | 4.159 | 4.19 | 20953 | 127 | 222 |
| turn 200 plain f32 | wgpu_safe | 36.3 | 8.09 | 9.35 | 4.128 | 4.08 | 20953 | 127 | 222 |
| turn 200 icm f32 | cpu | - | - | 2.28 | - | - | 0 | 34 | 29 |
| turn 200 icm f32 | metal_sub | 24.9 | 5.38 | 7.12 | 0.017 | 0.66 | 1815 | 34 | 73 |
| turn 200 icm f32 | metal_bf | 23.4 | 3.63 | 6.42 | 0.059 | 1.14 | 29625 | 63 | 106 |
| turn 200 icm f32 | wgpu | 36.3 | 8.31 | 9.10 | 4.160 | 4.21 | 20953 | 127 | 221 |
| turn 200 icm f32 | wgpu_safe | 36.5 | 8.34 | 9.27 | 4.058 | 4.09 | 20953 | 127 | 222 |
| turn 200 plain li | cpu | - | - | 2.17 | - | - | 0 | 26 | 20 |
| turn 200 plain li | metal_sub | 25.4 | 5.15 | 9.46 | 0.015 | 0.64 | 1815 | 33 | 74 |
| turn 200 plain li | metal_bf | 23.3 | 3.59 | 5.98 | 0.057 | 1.12 | 29680 | 67 | 106 |
| turn 200 plain li | wgpu | 32.8 | 6.20 | 8.11 | 1.968 | 2.04 | 11421 | 109 | 194 |
| turn 200 plain li | wgpu_safe | 34.0 | 6.29 | 8.17 | 2.020 | 2.08 | 11421 | 109 | 194 |
| flop 20 plain f32 | cpu | - | - | 51.01 | - | - | 0 | 552 | 547 |
| flop 20 plain f32 | metal_sub | 717.3 | 696.11 | 108.07 | 0.579 | 1.52 | 73044 | 459 | 450 |
| flop 20 plain f32 | metal_bf | 116.6 | 101.31 | 135.13 | 4.443 | 8.51 | 843641 | 973 | 992 |
| flop 20 plain f32 | wgpu | 384.1 | 267.76 | 201.77 | 137.483 | 139.72 | 544371 | 2019 | 2602 |
| flop 20 plain f32 | wgpu_safe | 384.1 | 269.23 | 190.98 | 139.158 | 138.35 | 544371 | 2019 | 2602 |
| flop 20 plain li | cpu | - | - | 43.92 | - | - | 0 | 303 | 298 |
| flop 20 plain li | metal_sub | 717.5 | 692.73 | 101.84 | 0.509 | 1.44 | 73044 | 459 | 449 |
| flop 20 plain li | metal_bf | 118.8 | 108.51 | 119.32 | 4.085 | 7.59 | 845140 | 985 | 1005 |
| flop 20 plain li | wgpu | 301.2 | 195.27 | 150.19 | 67.464 | 69.41 | 289578 | 1273 | 1830 |
| flop 20 plain li | wgpu_safe | 302.4 | 192.69 | 145.57 | 68.553 | 70.23 | 289578 | 1273 | 1830 |
| river 1000 plain compact | cpu | - | - | 0.14 | - | - | 0 | 8 | 3 |
| river 1000 plain compact | metal_sub | 29.2 | 0.84 | 3.16 | 0.001 | 0.83 | 71 | 22 | 72 |
| river 1000 plain compact | metal_bf | 24.4 | 0.89 | 2.70 | 0.001 | 1.74 | 140 | 38 | 88 |
| turn 200 plain compact | cpu | - | - | 2.54 | - | - | 0 | 19 | 13 |
| turn 200 plain compact | metal_sub | 26.1 | 5.27 | 10.83 | 0.016 | 0.64 | 1834 | 28 | 74 |
| turn 200 plain compact | metal_bf | 23.3 | 3.75 | 6.15 | 0.071 | 1.48 | 29690 | 60 | 108 |
| flop 20 plain compact | cpu | - | - | 42.10 | - | - | 0 | 122 | 117 |
| flop 20 plain compact | metal_sub | 715.5 | 666.22 | 114.58 | 0.569 | 1.49 | 73706 | 277 | 267 |
| flop 20 plain compact | metal_bf | 125.7 | 117.11 | 119.72 | 2.459 | 6.21 | 845471 | 956 | 1002 |
| river 1000 exact f32 | cpu | - | - | 3.49 | - | - | 0 | 72 | 67 |
| river 1000 exact f32 | metal_bf | 22.5 | 0.81 | 3.21 | 0.000 | 1.60 | 607 | 99 | 149 |
| turn 200 exact f32 | cpu | - | - | 103.87 | - | - | 0 | 120 | 114 |
| turn 200 exact f32 | metal_bf | 34.1 | 13.42 | 37.14 | 0.058 | 1.45 | 55690 | 196 | 246 |
