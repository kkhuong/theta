## The profile before any change (raw/pod1_profile_rtx4090)

| spot | nodes, terminals | ms per iteration | launches | sweeps | regret matching | updates | visiting nodes, reaches | the top walk (inside the others) |
|---|---|---|---|---|---|---|---|---|
| river_polar | 9, 5 | 0.0277 | 0.0275 (99 %) | 0 (0 %) | 0.00074 (3 %) | 0.00065 (2 %) | 4e-05 (0 %) | 8e-05 (0 %) |
| river | 33, 21 | 0.0592 | 0.0276 (47 %) | 0.0267 (45 %) | 0.00059 (1 %) | 0.00368 (6 %) | 0.00061 (1 %) | 0.00318 (5 %) |
| river_big | 141, 93 | 0.138 | 0.031 (22 %) | 0.0696 (50 %) | 0.0259 (19 %) | 0.00987 (7 %) | 0.00164 (1 %) | 0.0105 (8 %) |
| river_wide | 33, 21 | 0.151 | 0.0282 (19 %) | 0.0828 (55 %) | 0.025 (17 %) | 0.0144 (10 %) | 0.00057 (0 %) | 0.0282 (19 %) |
| turn | 7,089, 4,570 | 0.769 | 0.0207 (3 %) | 0.345 (45 %) | 0.0613 (8 %) | 0.00606 (1 %) | 0.336 (44 %) | 0.317 (41 %) |
| turn_big | 40,575, 26,388 | 24.4 | 0.0346 (0 %) | 15.7 (64 %) | 3.5 (14 %) | 2.05 (8 %) | 3.1 (13 %) | 0.373 (2 %) |
| flop | 191,844, 106,136 | 18.1 | 0.0352 (0 %) | 12.9 (71 %) | 2.24 (12 %) | 1.2 (7 %) | 1.7 (9 %) | 0.215 (1 %) |

## pod3_before_after_rtx4090

    date_utc: 2026-12-24T02:58:05Z
    mirror_commit: 61deea219c917b3a80a30d0e16eedcc073154057
    launched_from: 493c76c771dca8270dfd7f0b4af6c5be52926004
    gpu: NVIDIA GeForce RTX 4090, 595.112.13, 450.00 W, 3135 MHz
    cpus: 48, quota 
    cpu_model: AMD EPYC 7352 24-Core Processor
    rustc 1.100.1 (20ddd0171 2026-11-25)
    build_seconds: 268

Milliseconds per iteration: median (least-most).

| runtime | payoff | storage | spot | before | after | before / after | runs | exploitability, % of the pot, before / after | first iteration (compile), ms |
|---|---|---|---|---|---|---|---|---|---|
| CUDA | plain | f32 | river_polar | 0.03458 (0.02835-0.03627) | 0.02842 (0.02839-0.03061) | **1.22x** | 5 + 5 | 0.008091 / 0.008091 | 759 / 1152 |
| CUDA | plain | f32 | river | 0.05949 (0.05943-0.06261) | 0.05855 (0.05851-0.05913) | **1.02x** | 5 + 5 | 0.000172 / 0.000172 | 690 / 803 |
| CUDA | plain | f32 | river_big | 0.1389 (0.1387-0.139) | 0.08624 (0.08614-0.08644) | **1.61x** | 5 + 5 | 0.001295 / 0.001295 | 948 / 837 |
| CUDA | plain | f32 | river_wide | 0.1516 (0.151-0.1519) | 0.1554 (0.1497-0.1571) | **0.98x** | 5 + 5 | 0.001856 / 0.001856 | 1146 / 1362 |
| CUDA | plain | f32 | turn | 0.7845 (0.7821-0.8176) | 0.3901 (0.3897-0.3909) | **2.01x** | 5 + 5 | 0.0305 / 0.03146 | 1148 / 499 |
| CUDA | plain | f32 | turn_big | 25.19 (25.08-25.24) | 1.822 (1.821-1.823) | **13.83x** | 5 + 5 | 2.882 / 2.882 | 1804 / 549 |
| CUDA | plain | f32 | flop | 18.65 (18.57-18.7) | 8.309 (8.166-8.316) | **2.25x** | 5 + 5 | 1.176 / 1.176 | 2153 / 582 |
| CUDA | plain | f32 | flop_real | 706.9 (706.6-707.1) | 66.72 (66.68-66.76) | **10.59x** | 2 + 2 | 59.25 / 59.25 | 3501 / 791 |
| CUDA | plain | 16 | river | 0.06679 (0.06671-0.07109) | 0.06573 (0.06554-0.07023) | **1.02x** | 3 + 3 | 0.000527 / 0.000527 | 903 / 1031 |
| CUDA | plain | 16 | turn | 0.9696 (0.9659-0.9697) | 0.5463 (0.5459-0.5827) | **1.77x** | 3 + 3 | 0.05129 / 0.05129 | 1692 / 692 |
| CUDA | plain | 16 | turn_big | 28.67 (28.67-28.88) | 2.414 (2.411-2.415) | **11.88x** | 3 + 3 | 5.15 / 5.15 | 2646 / 831 |
| CUDA | plain | compact | river | 0.0664 (0.06639-0.07119) | 0.06554 (0.06547-0.0695) | **1.01x** | 3 + 3 | 0.01419 / 0.01419 | 912 / 1039 |
| CUDA | plain | compact | turn | 0.9444 (0.9413-0.9479) | 0.5477 (0.547-0.5858) | **1.72x** | 3 + 3 | 0.1007 / 0.1007 | 1719 / 759 |
| CUDA | plain | compact | turn_big | 27.38 (27.37-27.6) | 2.242 (2.242-2.386) | **12.21x** | 3 + 3 | 17.8 / 17.8 | 2666 / 805 |
| CUDA | plain | li | river | 0.05736 (0.05733-0.06145) | 0.05603 (0.056-0.05609) | **1.02x** | 3 + 3 | 0.002334 / 0.002334 | 655 / 806 |
| CUDA | plain | li | turn | 0.8654 (0.8165-0.8943) | 0.3741 (0.3739-0.3742) | **2.31x** | 3 + 3 | 0.08693 / 0.09027 | 1162 / 517 |
| CUDA | plain | li | turn_big | 23.69 (23.67-23.73) | 1.572 (1.571-1.664) | **15.07x** | 3 + 3 | 22.46 / 22.77 | 1793 / 549 |
| CUDA | exact | f32 | river | 0.3497 (0.3497-0.3499) | 0.3511 (0.351-0.3512) | **1.00x** | 3 + 3 | 0.007326 / 0.007326 | 272 / 421 |
| CUDA | exact | f32 | turn | 5.367 (5.257-5.377) | 4.471 (4.43-4.486) | **1.20x** | 3 + 3 | 0.8234 / 0.8234 | 600 / 588 |
| CUDA | icm | f32 | turn | 0.8278 (0.8148-0.8333) | 0.3911 (0.3908-0.3918) | **2.12x** | 3 + 3 | 0.000253 / 0.000253 | 1432 / 595 |

3-way (CUDA, double-float sums), milliseconds per iteration:

| spot | before | after | before / after | runs | largest gain, chips |
|---|---|---|---|---|---|
| river | 1.931 (1.928-1.942) | 0.54 (0.536-0.575) | **3.58x** | 3 + 3 | 0.0017 / 0.0017 |
| river_big | 3.403 (3.335-3.41) | 0.918 (0.918-0.92) | **3.71x** | 3 + 3 | 0.0387 / 0.0387 |
| turn_mid | 3.172 (3.126-3.175) | 1.972 (1.97-1.978) | **1.61x** | 3 + 3 | 0.0029 / 0.0029 |
| turn | 7.669 (7.579-7.697) | 5.752 (5.624-5.77) | **1.33x** | 3 + 3 | 0.0386 / 0.0386 |
| flop | 137.7 (137-138.3) | 137.9 (137.4-138.3) | **1.00x** | 2 + 2 | 2.0770 / 2.0770 |
| label | 169.9 (169.7-170) | 170 (169.7-170.3) | **1.00x** | 2 + 2 | 1.7470 / 1.7470 |

This machine's CPU, for scale: river 0.0889 ms (13 threads), river_big 0.348 ms (13 threads), turn 2.59 ms (13 threads), turn_big 13.1 ms (13 threads), flop 54.9 ms (13 threads).

## pod3_before_after_rtx4090, rivers again on the last commit's kernel

    date_utc: 2026-12-24T02:58:05Z
    mirror_commit: 61deea219c917b3a80a30d0e16eedcc073154057
    launched_from: 493c76c771dca8270dfd7f0b4af6c5be52926004
    gpu: NVIDIA GeForce RTX 4090, 595.112.13, 450.00 W, 3135 MHz
    cpus: 48, quota 
    cpu_model: AMD EPYC 7352 24-Core Processor
    rustc 1.100.1 (20ddd0171 2026-11-25)
    build_seconds: 268

Milliseconds per iteration: median (least-most).

| runtime | payoff | storage | spot | before | after | before / after | runs | exploitability, % of the pot, before / after | first iteration (compile), ms |
|---|---|---|---|---|---|---|---|---|---|
| CUDA | plain | f32 | river_polar | 0.03629 (0.03451-0.03853) | 0.0278 (0.02771-0.02971) | **1.31x** | 9 + 9 | 0.008091 / 0.008091 | 716 / 938 |
| CUDA | plain | f32 | river | 0.05978 (0.05969-0.06128) | 0.05923 (0.05913-0.0613) | **1.01x** | 9 + 9 | 0.000172 / 0.000172 | 650 / 655 |
| CUDA | plain | f32 | river_big | 0.1396 (0.1393-0.1397) | 0.087 (0.08692-0.08712) | **1.60x** | 9 + 9 | 0.001295 / 0.001295 | 885 / 658 |
| CUDA | plain | f32 | river_wide | 0.152 (0.1516-0.1525) | 0.1495 (0.1492-0.1571) | **1.02x** | 9 + 9 | 0.001856 / 0.001856 | 1033 / 1052 |

## pod3_before_after_rtx4090, Vulkan (CubeCL's wgpu runtime)

    date_utc: 2026-12-24T02:58:05Z
    mirror_commit: 61deea219c917b3a80a30d0e16eedcc073154057
    launched_from: 493c76c771dca8270dfd7f0b4af6c5be52926004
    gpu: NVIDIA GeForce RTX 4090, 595.112.13, 450.00 W, 3135 MHz
    cpus: 48, quota 
    cpu_model: AMD EPYC 7352 24-Core Processor
    rustc 1.100.1 (20ddd0171 2026-11-25)
    build_seconds: 268

Milliseconds per iteration: median (least-most).

| runtime | payoff | storage | spot | before | after | before / after | runs | exploitability, % of the pot, before / after | first iteration (compile), ms |
|---|---|---|---|---|---|---|---|---|---|
| Vulkan | plain | f32 | river | 0.07564 (0.07392-0.07595) | 0.07706 (0.07492-0.08511) | **0.98x** | 3 + 3 | 0.000676 / 0.000676 | 126 / 129 |
| Vulkan | plain | f32 | river_big | 0.2001 (0.1996-0.2136) | 0.1216 (0.12-0.1246) | **1.65x** | 3 + 3 | 0.007735 / 0.007735 | 162 / 127 |
| Vulkan | plain | f32 | turn | 1.12 (1.115-1.195) | 0.6399 (0.6399-0.6417) | **1.75x** | 3 + 3 | 0.4154 / 0.4023 | 208 / 131 |
| Vulkan | plain | f32 | turn_big | 31.58 (30.6-41.98) | 3.904 (3.887-4.084) | **8.09x** | 3 + 3 | 30.6 / 30.6 | 339 / 141 |
| Vulkan | plain | f32 | flop | 23.6 (23.56-40.55) | 15 (15-15.01) | **1.57x** | 3 + 3 | 48.19 / 48.19 | 364 / 227 |

## pod4_before_after_rtx2000ada

    date_utc: 2026-12-24T03:48:34Z
    mirror_commit: 61deea219c917b3a80a30d0e16eedcc073154057
    launched_from: 13932ccab3ddef47253ec6a887cb70c135127505
    gpu: NVIDIA RTX 2000 Ada Generation, 595.112.13, 70.00 W, 3105 MHz
    cpus: 48, quota 
    cpu_model: AMD EPYC 7352 24-Core Processor
    rustc 1.100.1 (20ddd0171 2026-11-25)
    build_seconds: 339

Milliseconds per iteration: median (least-most).

| runtime | payoff | storage | spot | before | after | before / after | runs | exploitability, % of the pot, before / after | first iteration (compile), ms |
|---|---|---|---|---|---|---|---|---|---|
| CUDA | plain | f32 | river_polar | 0.03203 (0.02739-0.03579) | 0.03391 (0.02926-0.03395) | **0.94x** | 5 + 5 | 0.008091 / 0.008091 | 798 / 1011 |
| CUDA | plain | f32 | river | 0.06423 (0.06415-0.06975) | 0.06296 (0.06267-0.06299) | **1.02x** | 5 + 5 | 0.000172 / 0.000172 | 666 / 659 |
| CUDA | plain | f32 | river_big | 0.1516 (0.1516-0.1682) | 0.1002 (0.1001-0.1003) | **1.51x** | 5 + 5 | 0.001295 / 0.001295 | 914 / 690 |
| CUDA | plain | f32 | river_wide | 0.1597 (0.1597-0.1743) | 0.1552 (0.1551-0.1744) | **1.03x** | 5 + 5 | 0.001856 / 0.001856 | 1090 / 1081 |
| CUDA | plain | f32 | turn | 2.708 (2.656-2.736) | 1.555 (1.555-1.556) | **1.74x** | 5 + 5 | 0.0305 / 0.03146 | 1176 / 511 |
| CUDA | plain | f32 | turn_big | 28.46 (28.18-28.56) | 9.353 (9.351-9.731) | **3.04x** | 5 + 5 | 2.882 / 2.882 | 1946 / 547 |
| CUDA | plain | f32 | flop | 71.83 (71.68-72.12) | 47.2 (47.05-47.53) | **1.52x** | 5 + 5 | 1.176 / 1.176 | 2375 / 660 |
| CUDA | plain | f32 | flop_real | 799.4 (799.3-799.6) | 397.4 (397.3-397.4) | **2.01x** | 2 + 2 | 59.25 / 59.25 | 5737 / 1201 |
| CUDA | plain | 16 | turn_big | 32.15 (31.98-32.32) | 11.9 (11.64-12.15) | **2.70x** | 2 + 2 | 5.15 / 5.15 | 4327 / 1151 |

3-way (CUDA, double-float sums), milliseconds per iteration:

| spot | before | after | before / after | runs | largest gain, chips |
|---|---|---|---|---|---|
| river | 1.986 (1.981-2.004) | 0.558 (0.557-0.576) | **3.56x** | 3 + 3 | 0.0017 / 0.0017 |
| river_big | 4.217 (4.196-4.388) | 2.487 (2.403-2.56) | **1.70x** | 3 + 3 | 0.0387 / 0.0387 |
| turn_mid | 9.431 (9.346-9.533) | 8.355 (8.333-8.508) | **1.13x** | 3 + 3 | 0.0029 / 0.0029 |
| turn | 29.28 (29.25-29.33) | 27.8 (27.76-27.88) | **1.05x** | 3 + 3 | 0.0386 / 0.0386 |
| flop | 751.2 (748.8-753.6) | 751.8 (751.8-751.9) | **1.00x** | 2 + 2 | 2.0770 / 2.0770 |
| label | 915.4 (911.1-919.7) | 918.5 (917.5-919.5) | **1.00x** | 2 + 2 | 1.7470 / 1.7470 |

This machine's CPU, for scale: river 0.0946 ms (5 threads), river_big 0.385 ms (5 threads), turn 5.37 ms (5 threads), turn_big 28.5 ms (5 threads), flop 125 ms (5 threads).

## pod4_before_after_rtx2000ada, the two small rivers again, longer runs

    date_utc: 2026-12-24T03:48:34Z
    mirror_commit: 61deea219c917b3a80a30d0e16eedcc073154057
    launched_from: 13932ccab3ddef47253ec6a887cb70c135127505
    gpu: NVIDIA RTX 2000 Ada Generation, 595.112.13, 70.00 W, 3105 MHz
    cpus: 48, quota 
    cpu_model: AMD EPYC 7352 24-Core Processor
    rustc 1.100.1 (20ddd0171 2026-11-25)
    build_seconds: 339

Milliseconds per iteration: median (least-most).

| runtime | payoff | storage | spot | before | after | before / after | runs | exploitability, % of the pot, before / after | first iteration (compile), ms |
|---|---|---|---|---|---|---|---|---|---|
| CUDA | plain | f32 | river_polar | 0.0327 (0.03078-0.03515) | 0.02939 (0.02926-0.02943) | **1.11x** | 12 + 12 | 0.001289 / 0.001289 | 771 / 1024 |
| CUDA | plain | f32 | river | 0.06412 (0.06407-0.06418) | 0.0629 (0.06283-0.06293) | **1.02x** | 12 + 12 | 1e-05 / 1e-05 | 721 / 715 |

