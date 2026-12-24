# Quality suite run

platform macos-aarch64, timing noisy, repeats 1, threads 4

| spot | group | exploitability | iterations | solve s (median) | spread | peak MB |
|---|---|---|---|---|---|---|
| 3bp_bb_btn_7h6h5c | 3bp | 0.2846 | 120.0 | 48.31 | - | 329 |
| 3bp_bb_btn_Ac9d4h | 3bp | 0.2024 | 187.0 | 64.45 | - | 485 |
| 3bp_bb_btn_Kh7d2c | 3bp | 0.2037 | 187.0 | 85.83 | - | 506 |
| 3bp_co_btn_9s9d4c | 3bp | 0.1848 | 187.0 | 97.62 | - | 343 |
| 3bp_co_btn_QhJh3c | 3bp | 0.2213 | 333.0 | 102.28 | - | 299 |
| 3bp_co_btn_Ts8c4d | 3bp | 0.2356 | 187.0 | 84.63 | - | 523 |
| 3way_flop_Kh7d2c | 3way | FAILED: exit None:  | null | NaN | - | 0 |
| 3way_flop_Th9h8c | 3way | FAILED: exit None:  | null | NaN | - | 0 |
| 3way_river_Kh7d2c5s9h | 3way | 0.2967 | 775.0 | 17.33 | - | 10 |
| 3way_turn_Kh7d2c5s | 3way | 0.7209 | 600.0 | 506.30 | - | 88 |
| bunching_srp_Kh7d2c | srp100 | 0.3674 | 187.0 | 1185.74 | - | 1475 |
| cash_rake_srp_Kh7d2c | srp100 | 0.3757 | 187.0 | 187.97 | - | 1382 |
| co_btn100_Ac7d2h | srp100 | 0.3339 | 233.0 | 129.31 | - | 822 |
| co_btn100_Js9s5d | srp100 | 0.4342 | 333.0 | 118.69 | - | 508 |
| co_btn100_Qd6s4h | srp100 | 0.4066 | 233.0 | 223.55 | - | 836 |
| fgs_depth1_4way | preflop | 0.0023 | 100.0 | 0.39 | - | 240 |
| icm_ft3_river | icm | 0.1950 | 96.0 | 0.18 | - | 10 |
| icm_ft9_srp_8h6h5c | icm | 0.4308 | 120.0 | 85.45 | - | 754 |
| icm_ft9_srp_Kh7d2c | icm | 0.4855 | 120.0 | 204.26 | - | 1224 |
| lock_ip_cbet70_Kh7d2c | nodelock | 0.3510 | 283.0 | 265.70 | - | 1387 |
| lock_ip_cbet_all_T98 | nodelock | 0.4319 | 233.0 | 110.02 | - | 821 |
| lock_oop_never_checkraise_Kh7d2c | nodelock | 0.3810 | 187.0 | 161.89 | - | 1390 |
| lock_river_overfold | nodelock | 0.1784 | 77.0 | 0.08 | - | 13 |
| mtt_bubble_srp_Kh7d2c | icm | 0.4726 | 150.0 | 128.42 | - | 1655 |
| pushfold_3way_icm | preflop | 0.0000 | 300.0 | 0.41 | - | 228 |
| pushfold_6max_icm_ft | preflop | 0.0000 | 300.0 | 2.25 | - | 98 |
| pushfold_hu_10bb | preflop | 0.0000 | 300.0 | 0.01 | - | 7 |
| raise_tree_hu_20bb | preflop | 0.0225 | 300.0 | 0.02 | - | 7 |
| river_3bp_Ac9d4hJs3c | river | 0.1534 | 96.0 | 0.16 | - | 9 |
| river_polar_KcQd7h4s2c | river | 0.0926 | 383.0 | 0.12 | - | 8 |
| river_srp100_As8h3dKd2c | river | 0.1613 | 120.0 | 0.28 | - | 9 |
| river_srp100_Kh7d2c5s9h | river | 0.1780 | 150.0 | 0.16 | - | 10 |
| river_srp100_Th9h8c2cAh | river | 0.1666 | 120.0 | 0.24 | - | 10 |
| river_srp40_Kh7d2cTd4s | river | 0.1665 | 96.0 | 0.12 | - | 10 |
| srp100_5s5d4c | srp100 | 0.3463 | 233.0 | 110.61 | - | 909 |
| srp100_8d7c6s | srp100 | 0.4757 | 187.0 | 190.34 | - | 1350 |
| srp100_AdKcQh | srp100 | 0.4099 | 283.0 | 452.55 | - | 1280 |
| srp100_As8h3d | srp100 | 0.4404 | 283.0 | 314.77 | - | 1319 |
| srp100_Jh4h2h | srp100 | 0.4711 | 333.0 | 52.22 | - | 421 |
| srp100_Kh7d2c | srp100 | 0.3838 | 187.0 | 97.93 | - | 1391 |
| srp100_Qh6h5c | srp100 | 0.4352 | 187.0 | 67.32 | - | 851 |
| srp100_Th9h8c | srp100 | 0.4926 | 333.0 | 305.73 | - | 813 |
| srp40_8h6h5c | srp40 | 0.4686 | 120.0 | 148.47 | - | 1011 |
| srp40_As5d3c | srp40 | 0.4762 | 187.0 | 388.16 | - | 1628 |
| srp40_Kh7d2c | srp40 | 0.4001 | 150.0 | 210.97 | - | 1656 |
| srp40_QdTd7c | srp40 | 0.4283 | 187.0 | 110.49 | - | 989 |
| turn_3bp_Ac9d4hJs | turn | 0.2972 | 96.0 | 0.93 | - | 16 |
| turn_srp100_As8h3dKd | turn | 0.2482 | 150.0 | 13.49 | - | 57 |
| turn_srp100_Kh7d2c5s | turn | 0.2950 | 150.0 | 8.05 | - | 61 |
| turn_srp100_Qh6h5cQs | turn | 0.2964 | 187.0 | 16.31 | - | 99 |
| turn_srp100_Th9h8c2c | turn | 0.2124 | 187.0 | 16.38 | - | 73 |
| turn_srp40_Kh7d2cTd | turn | 0.2271 | 96.0 | 2.23 | - | 41 |
