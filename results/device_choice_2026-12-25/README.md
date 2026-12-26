# CPU or GPU: the measurements behind the tables (2026-12-25)

What the README's device tables and [docs/DEVICES.md](../../docs/DEVICES.md) rest on. **Ante structure**: every postflop spot has its dead money in the pot, no
ante posted inside it; preflop spots name theirs. Times are the CPU's against the GPU's on the same machine; none compares two machines.

## M3 Pro, what is solved and every feature (2026-12-25)

949fe178b, `scripts/device-times.mjs`, quiet, on mains: 11 threads against the 14-core GPU. Whole calls to one running Theta, medians of three runs a side in turn
after a warm-up (long FGS solves: one). Every run starts from nothing (`THETA_HEAD_START=0`). 2-way to 0.3 % of the pot on rivers and
turns, 0.5 % on flops, 1.5 % in reports; 3-way 100 iterations, flops 20. The tables of the README rest on these. Every cell is below, under "Every cell"; raw: `raw/device_times/`.

- **The GPU's clear win is exact bunching**: 2.2x on a river, 2.4x on a turn. FGS at depth 3 with 6 players and depth 2 with 9: 1.1x.
- **Sharing a report** between the two: 1.1x, with a player model too.
- **Where the two stop at different checks** the whole times are of different work: the table gives the ratio an iteration beside it. On one turn `marginal`
  bunching (187 iterations on the CPU, 150 on the GPU) and `compact` (the same) look better for the GPU than they are, t^2 (120 and 150) worse.
- **A monotone flop in 16 bits** is slow on the GPU: 4.68 s against 1.26 in 32 bits there and 1.00 on the CPU, as the tree is written out in full. **No longer so:** since the reduced 16-bit trees (`results/sixteen_bit_reduced_2026-12-25`) the GPU solves the suit-reduced tree in 16 bits too, 3.07x faster an iteration on such a flop. This row, and every 16-bit time on a suited or paired turn or flop from before, is to be measured again; rainbow boards are as they were.
- **One cell failed by the script's fault**: "2-way flop, one nodelock" named two frequencies for three actions. Corrected and run again on d0c19cf39
  (`m3pro_flop_nodelock.jsonl`): 1,582 ms on the CPU, 2,018 on the GPU.

A first try let the CPU start from its last answer (one handle for every run) and is not used.

## M3 Pro, nodelocks solved from the start, and 200 iterations 3-way (2026-12-25, quiet)

Commit 949fe178b with bench edits (`local_bench_edits.log`), 11 threads against the 14-core GPU, plain chip EV unless named. The first run of each is a
warm-up; two counted. The GPU is the faster of the two Metal kernels: breadth-first on turns and flops, subtree on rivers.
Raw: `raw/m3pro_949fe178b/`.

2-way (pot 1000), to 0.3 % of the pot, solved from the start; ms, CPU / GPU / GPU over CPU:

| Spot | No nodelock | One decision nodelocked | OOP's whole first street nodelocked |
|---|---|---|---|
| River Kh7d2c5s9h, 32-bit | 3.7 / 11.2 / 3.0 | 1.3 / 6.2 / 4.8 | 1.4 / 7.0 / 5.0 |
| Turn, 32-bit | 228 / 327 / 1.43 | 138 / 201 / 1.46 | 42 / 75 / 1.76 |
| Turn, compact | 329 / 411 / 1.25 | 226 / 286 / 1.27 | 51 / 76 / 1.48 |
| Flop, 32-bit | 3687 / 5191 / 1.41 | 3727 / 5197 / 1.39 | 3488 / 5208 / 1.49 |
| Flop, compact | 5625 / 6499 / 1.16 | 4310 / 4966 / 1.15 | 3941 / 4976 / 1.26 |

River, compact, without nodelocks: 4.8 / 13.7 / 2.9. With one it is refused: 8-bit rows cannot be nodelocked.

3-way, 200 iterations:

| Spot | Decisions | CPU ms | GPU ms | GPU over CPU |
|---|---|---|---|---|
| River, chip EV | 65 | 245 | 531 | 2.2 |
| River, ICM | 65 | 292 | 1,875 | 6.4 |
| Turn, chip EV | 10,410 | 7,547 | 11,339 | 1.50 |
| Turn, ICM | 10,410 | 10,580 | 18,508 | 1.75 |

The answers agree everywhere. One board and one pair (3-way: one set) of ranges a street.

## M3 Pro, 2-way flops of 100bb (2026-12-25)

Kh7d2c, pot 610, 9,670 behind (100bb; the pot is dead money, no ante posted inside the solve), to 0.5 % of the pot, commit 949fe178b; one run each.
Raw: `raw/device_times/m3pro_big.jsonl` (its one 40bb flop has the GPU's side only so far).

| Tree | Storage | Full tree | CPU s | GPU s | GPU over CPU | Iterations, CPU / GPU |
|---|---|---|---|---|---|---|
| 1 bet size, 2 bets a street | 32-bit | 2.5 GB | 20.2 | 42.4 | 2.10 | 96 / 96 |
| 1 bet size, 2 bets a street | compact | 2.5 GB | 33.1 | 58.3 | 1.76 (2.31 an iteration) | 150 / 120 |
| 1 bet size, 3 bets a street | 32-bit | 4.0 GB | 46.9 | 105 | 2.24 | 150 / 150 |
| 1 bet size, 3 bets a street | compact | 4.0 GB | 81.5 | 149 | 1.82 (2.35 an iteration) | 233 / 187 |
| 2 bet sizes, 2 bets a street | compact | 13.6 GB | 314 | 668 | 2.13 | 283 / 283 |
| 2 bet sizes, 3 bets a street | compact | 21.6 GB | 587 | 1,329 | 2.26 | 333 / 333 |

Size does not turn the winner on this Mac: the small flop's CPU lead of 1.3x grows to about 2x. The memory check refused the GPU runs in `compact` but the smallest until its
limit was raised by hand (`raised`): it counts too much there.

## Earlier Mac timings used in the tables

M3 Pro, quiet, from the Mac test log of 2026-12-23 to 25 (branch `theta-mac-checks-1224`, `results/mac_checks_2026-12-23`: not on main; its raw logs are named).

| What | Commit | Numbers | Raw log there |
|---|---|---|---|
| FGS, whole trees, 3 runs, BB ante 1bb posted first from the stack | 062ec50b6 | s, CPU / GPU: 9 players depth 2 11.20 / 8.88; 6 players depth 3 6.50 / 4.74; 6 players depth 2 0.376 / 0.430 | 61-64 |
| Preflop Monte Carlo, 14 spots (antes: `../preflop_mc_gpu_2026-12-23`) | e185742cc | the GPU at 0.37 to 0.45x of 11 threads | `66_mc_bench.log` |
| 3-way, seconds per iteration, 3 runs | c3a4134f7 | CPU / GPU: river 0.0012 / 0.0109, turn 0.0393 / 0.0441, a wide flop 1.676 / 1.891; older code on both sides | 61-64 |
| Reports of 4 flops, 8 kinds, 2 runs | 8d64ba81e | s, CPU / GPU / shared: 12bb 8.8 / 10.4 / 7.7; 35bb 20.2 / 25.5 / 17.8; 100bb 28.7 / 36.1 / 24.4; 200bb 38.8 / 51.3 / 38.4 | `32_report_both/` |

## From results folders on main

| What | Machines | Folder |
|---|---|---|
| 2-way and 3-way whole solves, 12 to 10,410 decisions, chip EV | RTX 4090 and Ryzen 9 7950X (8 and 4 threads); RTX 2000 Ada and EPYC 7502 (6 threads) | `gpu_crossover_2026-12-24` |
| Storages and exact bunching, per iteration, CUDA and Vulkan | RTX 4090 pod (**its CPU was not recorded**) | `gpu_cubecl_storage_2026-12-21` |
| 3-way flops, whole solves | RTX 3090 and 6 threads of a Ryzen 7 5800X; the CPU code is older | `gpu_3way_cubecl_2026-12-21` |
| 3-way ICM, bounties, FGS, per iteration | RTX A5000 and 7 threads | `3way_icm_gpu_2026-12-24` |
| FGS by depth; CUDA and Vulkan | RTX 4090 and 10 cores of an EPYC 7K62 | `fgs_gpu_2026-12-24` |
| Preflop Monte Carlo; CUDA and Vulkan | NVIDIA L4 and 15 threads | `preflop_mc_gpu_2026-12-23` |
| Enumerated preflop, BB ante 1bb posted first from the stack | M3 Pro, **not quiet** | `preflop_gpu_2026-12-22` |
| Exact bunching, ICM, chip EV per iteration | M3 Pro, 2026-12-14: older code on both sides | `finish_2026-12-14.md`, `tune_any_machine_2026-12-19` |
| Realization's flops | M3 Pro, quiet, older CPU code | `gpu_everywhere_1_2026-12-22` |
| Bunching methods; suit symmetry; storages; averaging | CPU | `bunching_2026-12-14.md`, `bunching_everywhere_2026-12-24`, `iso_api_2026-12-14.md`, `gtopen_port_2026-12-20`, `storage_compare_2026-12-20`, `averaging_weight_fast_2026-12-24` |

CPU code got faster on 2026-12-23 and GPU code on 2026-12-24: a ratio from before is a direction, not a number to plan by.

## Not measured: the program of the next runs

`scripts/device-times.mjs` times these, a feature against the same solve without it, on every device, rivers and turns first:

    cargo build --release --locked -p theta-server --features gpu                # a Mac
    cargo build --release --locked -p theta-server --features gpu-cubecl-cuda    # NVIDIA; Vulkan: the same program with THETA_CUBECL_RUNTIME=wgpu
    node scripts/device-times.mjs target/release/theta-website OUT.jsonl --street river,turn --minutes 120
    node scripts/device-times.mjs target/release/theta-website OUT.jsonl --street preflop --minutes 60
    node scripts/device-times.mjs target/release/theta-website OUT_hrc.jsonl --hrc
    node scripts/device-times.mjs target/release/theta-website OUT.jsonl --street flop --minutes 180

- An NVIDIA card (CUDA, Vulkan): every cell above; what the tables say of one comes from the older folders.
- The M3 Pro: rake, satellites, bounties, MTT ICM and FGS on flops; dead-card rivers.
- Realization on anything but an M3 Pro.

In no script yet: dead-card rivers on and off, whole equity realizations, Play, exact and separable bunching on flops, FGS on flops, 4-way turns and flops, peak memory,
AMD and Intel GPUs, M-series Max and Ultra.

## Every cell: M3 Pro

`node table.mjs raw/device_times/m3pro.jsonl` writes it. Refused: the device does not run it. HRC mode (`m3pro_hrc.jsonl`): 6 players push/fold, 0.54 s, the CPU only.

| Cell | CPU ms | GPU ms | GPU over CPU | Iterations | Against the solve without it: CPU, GPU |
|---|---|---|---|---|---|
| 3-way river | 92.3 | 194 | 2.10 |  |  |
| 4-way river | 1,898 | – | – |  |  |
| 3-way river, rake | 92.8 | 193 | 2.08 |  | 1.01, 1.00 |
| 3-way river, ICM | 113 | 604 | 5.35 |  | 1.22, 3.12 |
| 3-way river, satellite | 108 | 595 | 5.50 |  | 1.17, 3.07 |
| 3-way river, bounty, plain | 110 | 596 | 5.43 |  | 1.19, 3.08 |
| 3-way river, bounty, progressive | 110 | 598 | 5.45 |  | 1.19, 3.09 |
| 3-way river, MTT ICM, 200 others | 114 | 588 | 5.14 |  | 1.24, 3.04 |
| 3-way river, FGS depth 1 | 151 | 672 | 4.45 |  | 1.64, 3.47 |
| 3-way river, FGS depth 2 | 248 | 762 | 3.07 |  | 2.69, 3.93 |
| 3-way river, FGS depth 3 | 1,230 | 1,736 | 1.41 |  | 13.33, 8.97 |
| 3-way river, bunching marginal | 83.0 | 193 | 2.33 |  | 0.90, 1.00 |
| 3-way river, 32-bit | 93.2 | 192 | 2.06 |  | 1.01, 0.99 |
| 3-way river, low memory | 91.7 | 190 | 2.07 |  | 0.99, 0.98 |
| 3-way river, averaging t^4 | 90.6 | 195 | 2.15 |  | 0.98, 1.01 |
| 3-way river, nodelock | 92.3 | refused | – |  | 1.00, – |
| 2-way river | 12.4 | 23.3 | 1.87 | 62 |  |
| 2-way river, chip EV with rake | 12.2 | 31.4 | 2.57 | 62 | 0.98, 1.35 |
| 2-way river, ICM | 14.0 | 30.8 | 2.20 | 77 | 1.13, 1.32 |
| 2-way river, satellite | 14.9 | 35.0 | 2.35 | 96 | 1.19, 1.50 |
| 2-way river, bounty, plain | 13.5 | 25.2 | 1.87 | 77 | 1.08, 1.08 |
| 2-way river, bounty, progressive | 12.9 | 32.5 | 2.51 | 62 | 1.04, 1.39 |
| 2-way river, MTT ICM, 200 others | 14.5 | 27.4 | 1.89 | 77 | 1.16, 1.17 |
| 2-way river, FGS depth 1 | 39.3 | 66.6 | 1.70 | 96 | 3.16, 2.86 |
| 2-way river, FGS depth 2 | 78.4 | 86.6 | 1.10 | 77 | 6.30, 3.71 |
| 2-way river, FGS depth 3 | 797 | 828 | 1.04 | 96 | 64.10, 35.52 |
| 2-way river, FGS automatic depth, bounty | 80.1 | 88.2 | 1.10 | 62 | 6.44, 3.78 |
| 2-way river, bunching marginal | 18.6 | 28.9 | 1.55 | 62 | 1.50, 1.24 |
| 2-way river, bunching separable | 49.2 | refused | – | 62 | 3.95, – |
| 2-way river, bunching exact | 335 | 153 | 0.46 | 62 | 26.92, 6.56 |
| 2-way river, exact bunching with ICM | 457 | 230 | 0.50 | 77 | 36.71, 9.86 |
| 2-way river, low memory | 14.2 | 36.2 | 2.55 | 77 | 1.14, 1.55 |
| 2-way river, 16-bit | 13.0 | 24.0 | 1.84 | 77 | 1.05, 1.03 |
| 2-way river, compact | 14.3 | 34.0 | 2.38 | 62 | 1.15, 1.46 |
| 2-way river, compact, averaged | 12.8 | refused | – | 62 | 1.03, – |
| 2-way river, averaging t^2 | 11.5 | 22.6 | 1.97 | 62 | 0.92, 0.97 |
| 2-way river, averaging t^4 | 11.6 | 25.2 | 2.17 | 62 | 0.93, 1.08 |
| 2-way river, one nodelock | 14.2 | 20.9 | 1.47 | 30 | 1.14, 0.90 |
| 2-way river, frequency target | 19.8 | 32.2 | 1.63 | 40 | 1.59, 1.38 |
| 2-way river, player model | 5.2 | 11.3 | 2.18 | 30 | 0.42, 0.48 |
| 2-way turn | 245 | 356 | 1.45 | 120 |  |
| 2-way turn, big menu | 1,484 | 2,192 | 1.48 | 233 |  |
| 3-way turn | 1,020 | 1,338 | 1.31 |  |  |
| 2-way turn, chip EV with rake | 258 | 366 | 1.42 | 120 | 1.05, 1.03 |
| 2-way turn, ICM | 355 | 472 | 1.33 | 150 | 1.45, 1.33 |
| 2-way turn, satellite | 362 | 491 | 1.36 | 150 | 1.48, 1.38 |
| 2-way turn, bounty, plain | 351 | 474 | 1.35 | 150 | 1.44, 1.33 |
| 2-way turn, bounty, progressive | 292 | 392 | 1.34 | 120 | 1.20, 1.10 |
| 2-way turn, MTT ICM, 200 others | 294 | 395 | 1.34 | 120 | 1.20, 1.11 |
| 2-way turn, FGS depth 1 | 460 | 469 | 1.02 | 120 | 1.88, 1.32 |
| 2-way turn, FGS depth 2 | 518 | 533 | 1.03 | 120 | 2.12, 1.50 |
| 2-way turn, FGS depth 3 | 1,801 | 1,812 | 1.01 | 150 | 7.36, 5.09 |
| 2-way turn, FGS automatic depth, bounty | 494 | 628 | 1.27; 1.09 an iteration | 120 / 150 | 2.02, 1.77 |
| 2-way turn, bunching marginal | 585 | 502 | 0.86; 1.06 an iteration | 187 / 150 | 2.39, 1.41 |
| 2-way turn, bunching separable | 2,365 | refused | – | 150 | 9.67, – |
| 2-way turn, bunching exact | 13,813 | 5,796 | 0.42 | 120 | 56.45, 16.30 |
| 2-way turn, exact bunching with ICM | 19,571 | 8,879 | 0.45 | 150 | 79.98, 24.96 |
| 2-way turn, low memory | 333 | 490 | 1.47 | 187 | 1.36, 1.38 |
| 2-way turn, 16-bit | 262 | 505 | 1.93 | 120 | 1.07, 1.42 |
| 2-way turn, compact | 410 | 447 | 1.09; 1.37 an iteration | 187 / 150 | 1.67, 1.26 |
| 2-way turn, compact, averaged | 369 | refused | – | 150 | 1.51, – |
| 2-way turn, averaging t^2 | 243 | 436 | 1.79; 1.49 an iteration | 120 / 150 | 0.99, 1.23 |
| 2-way turn, averaging t^4 | 238 | 368 | 1.54 | 120 | 0.97, 1.03 |
| 2-way turn, one nodelock | 117 | 164 | 1.41 | 40 | 0.48, 0.46 |
| 2-way turn, frequency target | 169 | 204 | 1.20; 1.59 an iteration | 62 / 50 | 0.69, 0.57 |
| 2-way turn, player model | 88.8 | 136 | 1.54 | 40 | 0.36, 0.38 |
| 3-way turn, rake | 997 | 1,299 | 1.30 |  | 0.98, 0.97 |
| 3-way turn, ICM | 1,409 | 2,242 | 1.59 |  | 1.38, 1.68 |
| 3-way turn, satellite | 1,411 | 2,272 | 1.61 |  | 1.38, 1.70 |
| 3-way turn, bounty, plain | 1,374 | 2,251 | 1.64 |  | 1.35, 1.68 |
| 3-way turn, bounty, progressive | 1,416 | 2,243 | 1.58 |  | 1.39, 1.68 |
| 3-way turn, MTT ICM, 200 others | 1,457 | 2,329 | 1.60 |  | 1.43, 1.74 |
| 3-way turn, FGS depth 1 | 1,988 | 2,396 | 1.21 |  | 1.95, 1.79 |
| 3-way turn, FGS depth 2 | 2,093 | 2,503 | 1.20 |  | 2.05, 1.87 |
| 3-way turn, FGS depth 3 | 3,028 | 3,471 | 1.15 |  | 2.97, 2.59 |
| 3-way turn, bunching marginal | 1,590 | 1,478 | 0.93 |  | 1.56, 1.10 |
| 3-way turn, 32-bit | 974 | 1,343 | 1.38 |  | 0.95, 1.00 |
| 3-way turn, low memory | 977 | 1,309 | 1.34 |  | 0.96, 0.98 |
| 3-way turn, averaging t^4 | 997 | 1,344 | 1.35 |  | 0.98, 1.00 |
| 3-way turn, nodelock | 981 | refused | – |  | 0.96, – |
| 3-way turn two-tone, every suit written out | 1,010 | 1,363 | 1.35 |  |  |
| 3-way turn two-tone, suit symmetry | 1,007 | 1,369 | 1.36 |  | 1.00, 1.00 |
| 2-way turn two-tone, every suit written out | 242 | 361 | 1.49 | 120 |  |
| 2-way turn two-tone, suit symmetry | 241 | 357 | 1.48 | 120 | 1.00, 0.99 |
| preflop enumerated, 3 players push/fold | 752 | 777 | 1.03 |  |  |
| preflop enumerated, 6 players push/fold | 1,970 | 2,048 | 1.04 |  |  |
| preflop enumerated, 9 players push/fold | 5,102 | 5,392 | 1.06 |  |  |
| preflop enumerated, 6 players raise tree, CFR+ | 11,323 | refused | – |  |  |
| preflop Monte Carlo, 3 players push/fold | 254 | 666 | 2.62 |  |  |
| preflop Monte Carlo, 6 players push/fold | 545 | 1,455 | 2.67 |  |  |
| preflop Monte Carlo, 9 players push/fold | 959 | 2,494 | 2.60 |  |  |
| preflop enumerated, 6 players push/fold, bunching off | 617 | 566 | 0.92 |  | 0.31, 0.28 |
| preflop enumerated, 6 players push/fold, ICM | 1,938 | 2,049 | 1.06 |  | 0.98, 1.00 |
| preflop Monte Carlo, 6 players push/fold, ICM | 510 | 1,291 | 2.53 |  | 0.94, 0.89 |
| preflop enumerated, 6 players push/fold, bounty, progressive | 1,981 | 2,109 | 1.06 |  | 1.01, 1.03 |
| preflop Monte Carlo, 6 players push/fold, bounty, progressive | 528 | 1,372 | 2.60 |  | 0.97, 0.94 |
| preflop enumerated, 6 players push/fold, satellite | 1,594 | 1,664 | 1.04 |  | 0.81, 0.81 |
| preflop Monte Carlo, 6 players push/fold, satellite | 509 | 1,250 | 2.45 |  | 0.94, 0.86 |
| preflop enumerated, 6 players push/fold, MTT ICM, 200 others | 2,015 | 2,098 | 1.04 |  | 1.02, 1.02 |
| preflop Monte Carlo, 6 players push/fold, MTT ICM, 200 others | 544 | 1,444 | 2.65 |  | 1.00, 0.99 |
| preflop enumerated, 3 players push/fold, FGS depth 1 | 767 | refused | – |  | 1.02, – |
| preflop enumerated, 3 players push/fold, FGS depth 2 | 757 | refused | – |  | 1.01, – |
| preflop enumerated, 3 players push/fold, FGS depth 3 | 750 | refused | – |  | 1.00, – |
| preflop enumerated, 3 players push/fold, FGS depth 6 | 899 | 883 | 0.98 |  | 1.20, 1.14 |
| preflop enumerated, 4 players push/fold, FGS depth 3 | 954 | 985 | 1.03 |  | –, – |
| preflop enumerated, 6 players push/fold, FGS depth 1 | 1,842 | refused | – |  | 0.93, – |
| preflop enumerated, 6 players push/fold, FGS depth 2 | 2,186 | 2,347 | 1.07 |  | 1.11, 1.15 |
| preflop enumerated, 6 players push/fold, FGS depth 3 | 6,952 | 6,136 | 0.88 |  | 3.53, 3.00 |
| preflop enumerated, 9 players push/fold, FGS depth 1 | 5,245 | refused | – |  | 1.03, – |
| preflop enumerated, 9 players push/fold, FGS depth 2 | 14,532 | 12,854 | 0.88 |  | 2.85, 2.38 |
| preflop enumerated, 6 players push/fold, FGS depth 2, bounty | 2,480 | 2,685 | 1.08 |  | 1.26, 1.31 |
| 2-way flop | 2,532 | 3,388 | 1.34 | 50 |  |
| report of 4 flops | 8,988 | 11,123; both 8,033 | 1.24; both 0.89 |  |  |
| report of 4 flops, player model | 13,545 | 17,129; both 12,174 | 1.26; both 0.90 |  | 1.51, 1.54 |
| 3-way flop | 11,234 | 15,878 | 1.41 |  |  |
| 2-way flop, ICM | 3,228 | 4,164 | 1.29 | 50 | 1.27, 1.23 |
| 2-way flop, bunching marginal | 3,301 | 3,812 | 1.15 | 50 | 1.30, 1.13 |
| 2-way flop, low memory | 2,811 | 3,808 | 1.35 | 62 | 1.11, 1.12 |
| 2-way flop, 16-bit | 2,678 | 4,658 | 1.74 | 50 | 1.06, 1.37 |
| 2-way flop, compact | 3,265 | 4,620 | 1.42; 1.18 an iteration | 62 / 77 | 1.29, 1.36 |
| 2-way flop, compact, averaged | 2,976 | refused | – | 50 | 1.18, – |
| 2-way flop, averaging t^2 | 3,032 | 4,039 | 1.33 | 62 | 1.20, 1.19 |
| 2-way flop, averaging t^4 | 2,543 | 3,400 | 1.34 | 50 | 1.00, 1.00 |
| 2-way flop, one nodelock | refused | refused | – | – | –, – |
| 2-way flop, frequency target | 2,329 | 2,866 | 1.23 | 30 | 0.92, 0.85 |
| 2-way flop, player model | 1,464 | 2,031 | 1.39 | 30 | 0.58, 0.60 |
| 2-way flop rainbow, every suit written out | 2,532 | 3,404 | 1.34 | 50 |  |
| 2-way flop rainbow, suit symmetry | 2,539 | 3,393 | 1.34 | 50 | 1.00, 1.00 |
| 2-way flop two-tone, every suit written out | 2,566 | 3,391 | 1.32 | 50 |  |
| 2-way flop two-tone, suit symmetry | 1,701 | 2,343 | 1.38 | 50 | 0.66, 0.69 |
| 2-way flop paired, every suit written out | 2,464 | 3,327 | 1.35 | 50 |  |
| 2-way flop paired, suit symmetry | 1,676 | 2,383 | 1.42 | 50 | 0.68, 0.72 |
| 2-way flop monotone, every suit written out | 2,556 | 3,419 | 1.34 | 50 |  |
| 2-way flop monotone, suit symmetry | 969 | 1,264 | 1.30 | 50 | 0.38, 0.37 |
| 2-way flop monotone, suit symmetry, 16-bit | 996 | 4,676 | 4.70 | 50 | 1.03, 3.70 |
| 3-way flop, ICM | 15,961 | 24,232 | 1.52 |  | 1.42, 1.53 |

Not run on a device, and what it said:

- gpu: node locks run on the CPU (the 3-way GPU kernel has no locks yet)
  - 3-way river, nodelock; 3-way turn, nodelock
- gpu: solved on the CPU: separable bunching is not on the GPU (methods "marginal" and "exact" are)
  - 2-way river, bunching separable; 2-way turn, bunching separable
- gpu: solved on the CPU: storage compact_avg runs on the CPU only (no GPU kernel keeps its sums)
  - 2-way river, compact, averaged; 2-way turn, compact, averaged; 2-way flop, compact, averaged
- gpu: solved on the CPU: bunching: a two-way showdown after a third player put chips in and folded has bunched and three-way updates, and the GPU kernel knows the plain three-way table only: the solve stays on the CPU
  - preflop enumerated, 6 players raise tree, CFR+
- gpu: solved on the CPU: no batch of future hands reached the 704 the GPU needs to pay
  - preflop enumerated, 3 players push/fold, FGS depth 1; preflop enumerated, 3 players push/fold, FGS depth 2; preflop enumerated, 3 players push/fold, FGS depth 3; preflop enumerated, 6 players push/fold, FGS depth 1; preflop enumerated, 9 players push/fold, FGS depth 1
- cpu: strategy "all": 2 frequencies for 3 actions
  - 2-way flop, one nodelock
- gpu: strategy "all": 2 frequencies for 3 actions
  - 2-way flop, one nodelock
