# CPU micro-optimisations: huge pages, vector lanes, PGO, prefetch, unchecked reads (2026-12-23, branch theta-cpu-micro)

Base: 4a2f780d, the finished first stage (`results/cpu_speed_2026-12-23`), called stage1 below. Same bits in every run of every
table. No setting, default or answer changes. A change stays only with about 2 % or more in a repeated, rotated A/B.

| idea | result | verdict |
|---|---|---|
| Huge pages for the solver arenas (Linux) | first iteration 0.16-0.71 of the time, later ones unchanged; whole flop solve to 0.3 %: 0.98 (repeated by the review) | **kept** |
| Lane arithmetic in one AVX register (x86-64-v3, native) | ICM iterations 0.91-0.95, checks 0.88-0.93; chip EV 3-way 0.96-1.01, checks 0.92-0.98; heads-up unchanged | **kept** |
| Profile-guided build | before the AVX change: ICM 0.88, 3-way 0.94, heads-up 0.99-1.06. After it: nothing left | dropped |
| Software prefetch of regret and sum rows | 0.98-1.06, both forms | dropped |
| Unchecked reads in the 3-way kernels | on top of the AVX change: 0.95-1.13, no direction | dropped |
| Padded tables with masked indices (no bounds checks, safe code) | 0.97-1.05 | dropped |

**Platforms.** Huge pages act on Linux only (x86-64 and arm64), the AVX register only in x86-64 builds with AVX. macOS and Windows
without AVX run the same code as stage1, Linux without AVX the same code on huge pages, so **no Mac timing is owed for this stage**
(stage1's are). Linux on arm64 was not timed.

## 1. Huge pages (kept)

A tree's arenas are mapped from the OS. Linux backs them with 4 KiB pages, and touching each for the first time is a page fault:
130,000 of them for a 500 MB flop. `arena.rs` now asks for 2 MiB pages (`madvise(MADV_HUGEPAGE)`), which Ubuntu and most distributions
give only to programs that ask. The first iteration, which touches the whole arena, runs 2-6 times faster.

It is a one-off saving per solve, not a faster iteration: with more rounds, later iterations read 0.96-1.00 and checks 0.99-1.01 (second
table, arm `hugepages`: the same binary with the advice switched on). So big trees and short solves gain most, and long solves on small
trees nothing. Peak memory does not change, because the arenas are written whole anyway.

Whole runs of `pf_perf` (seconds, tree build included, medians of alternating pairs; the first row is a full solve to 0.3 % of the
pot, the others a fixed 10 or 20 iterations, which favours this change):

| spot | iterations | stage1 s | new s | ratio (range) | peak MB before | after | exploitability |
|---|---|---|---|---|---|---|---|
| flop_small 16bit | 130 | 43.56 | 41.26 | 0.930 (0.88-1.01) | 1435 | 1435 | same |
| flop_srp20 16bit | 10 | 17.27 | 12.20 | 0.706 (0.71-0.83) | 6477 | 6477 | same |
| flop_small compact | 10 | 3.89 | 3.11 | 0.854 (0.78-0.85) | 179 | 179 | same |
| flop_small f32 | 20 | 7.64 | 6.58 | 0.860 (0.84-0.88) | 970 | 970 | same |

Later iterations alone, more rounds:

| spot | part | stage1 (ms) | hugepages (ms) | ratio | new (ms) | ratio |
|---|---|---|---|---|---|---|
| hu Th9h6c 16bit | first iteration | 752.84 | 180.25 | 0.26 (0.22-0.26) | 203.03 | 0.25 (0.24-0.26) |
| hu Th9h6c 16bit | a later iteration | 205.52 | 205.16 | 0.98 (0.92-1.04) | 205.52 | 0.99 (0.97-1.02) |
| hu Th9h6c 16bit | a check | 150.03 | 151.66 | 1.00 (0.90-1.04) | 152.97 | 0.99 (0.92-1.09) |
| hu Kh7d2c5s f32 | first iteration | 45.27 | 9.88 | 0.21 (0.19-0.23) | 9.83 | 0.22 (0.20-0.23) |
| hu Kh7d2c5s f32 | a later iteration | 4.58 | 4.57 | 1.00 (0.97-1.04) | 4.55 | 1.00 (0.97-1.06) |
| hu Kh7d2c5s f32 | a check | 3.70 | 3.89 | 1.01 (0.97-1.07) | 3.83 | 1.02 (0.91-1.08) |
| hu Th9h6c2s 16bit | first iteration | 27.80 | 13.01 | 0.45 (0.42-0.48) | 13.30 | 0.47 (0.44-0.50) |
| hu Th9h6c2s 16bit | a later iteration | 5.97 | 5.69 | 0.96 (0.94-1.01) | 5.61 | 0.94 (0.88-1.01) |
| hu Th9h6c2s 16bit | a check | 4.21 | 3.79 | 0.99 (0.84-1.05) | 3.87 | 0.96 (0.86-1.09) |

The first row's 0.930 is noise in part: the saving is one first iteration, 0.5-1 s, about 2 % of that solve. Three quiet pairs of the
review gave 0.97-0.99 ([REVIEW.md](REVIEW.md)).

The cost of a page fault depends on the machine: this one is a virtual machine, where faults are dear. On bare metal expect
less. The nightly x86 job's own huge-page trial (`scripts/ci-x86-nightly.sh`) runs in the public mirror's CI, outside
the repositories this work had access to, so its results are not used here.

## 2. Lane arithmetic in an AVX register (kept)

The lane kernels of stage1 are written on arrays of four f64 and leave it to the compiler to use vector registers. The disassembly showed
that it did not always: in `folded_showdown` and `semi` (ICM) the innermost loops multiplied one lane at a time, because a choice between two
values (`if stronger { a } else { b }`) made the compiler split the arrays. The four primitives (`simd::v`: add, subtract, multiply, f32 to
f64) now go through one AVX register where the build has AVX. Instructions for one
iteration of `Ks8d4c7h` (callgrind, tree build and fingerprint included): ICM 5.41 G to 4.63 G, chip EV 3.24 G to 3.11 G.

Heads-up kernels were vectorised already and do not change. The arrays remain the safe variant and the code of every other build.

| spot | part | stage1 (ms) | new (ms) | ratio |
|---|---|---|---|---|
| hu Kh7d2c5s f32 | first iteration | 42.52 | 8.58 | 0.21 (0.19-0.21) |
| hu Kh7d2c5s f32 | a later iteration | 4.11 | 4.11 | 1.03 (1.00-1.07) |
| hu Kh7d2c5s f32 | a check | 3.29 | 3.31 | 1.00 (0.91-1.03) |
| hu Kh7d2c5s 16bit | first iteration | 23.82 | 11.11 | 0.47 (0.43-0.54) |
| hu Kh7d2c5s 16bit | a later iteration | 4.65 | 4.79 | 1.00 (0.97-1.05) |
| hu Kh7d2c5s 16bit | a check | 3.28 | 3.36 | 0.96 (0.94-1.12) |
| hu Th9h6c2s 16bit | first iteration | 23.23 | 11.24 | 0.50 (0.42-0.53) |
| hu Th9h6c2s 16bit | a later iteration | 4.76 | 4.80 | 1.02 (0.98-1.09) |
| hu Th9h6c2s 16bit | a check | 3.33 | 3.34 | 1.01 (0.99-1.06) |
| hu Th9h6c2s compact | first iteration | 13.75 | 6.11 | 0.42 (0.38-0.44) |
| hu Th9h6c2s compact | a later iteration | 5.02 | 5.16 | 1.01 (0.97-1.06) |
| hu Th9h6c2s compact | a check | 3.86 | 3.60 | 0.98 (0.90-1.00) |
| hu Kh7d2c5s9h 16bit | first iteration | 0.26 | 0.28 | 1.00 (0.97-1.13) |
| hu Kh7d2c5s9h 16bit | a later iteration | 0.08 | 0.07 | 0.97 (0.90-1.02) |
| hu Kh7d2c5s9h 16bit | a check | 0.05 | 0.06 | 1.02 (0.98-1.04) |
| 3way Ks8d4c7h 16bit | first iteration | 185.19 | 114.56 | 0.62 (0.60-0.65) |
| 3way Ks8d4c7h 16bit | a later iteration | 96.85 | 94.47 | 0.97 (0.95-0.99) |
| 3way Ks8d4c7h 16bit | a check | 181.69 | 172.99 | 0.98 (0.89-1.05) |
| 3way Th9h6c2s 16bit | first iteration | 151.78 | 97.63 | 0.67 (0.61-0.70) |
| 3way Th9h6c2s 16bit | a later iteration | 83.85 | 82.65 | 0.95 (0.93-0.97) |
| 3way Th9h6c2s 16bit | a check | 150.21 | 143.86 | 0.93 (0.92-0.97) |
| 3way 8d8c3hKs f32 | first iteration | 190.76 | 98.43 | 0.52 (0.46-0.55) |
| 3way 8d8c3hKs f32 | a later iteration | 76.00 | 75.44 | 1.01 (0.97-1.05) |
| 3way 8d8c3hKs f32 | a check | 147.86 | 142.20 | 0.92 (0.89-0.98) |
| 3icm Ks8d4c7h 16bit | first iteration | 230.50 | 140.13 | 0.63 (0.59-0.71) |
| 3icm Ks8d4c7h 16bit | a later iteration | 123.91 | 117.03 | 0.91 (0.87-1.00) |
| 3icm Ks8d4c7h 16bit | a check | 255.59 | 229.65 | 0.88 (0.86-1.03) |
| 3icm Th9h6c2s 16bit | first iteration | 221.93 | 132.74 | 0.63 (0.59-0.64) |
| 3icm Th9h6c2s 16bit | a later iteration | 119.34 | 108.38 | 0.92 (0.90-0.94) |
| 3icm Th9h6c2s 16bit | a check | 255.99 | 227.40 | 0.88 (0.84-0.89) |
| 3icm Ks8d4c7h2s 16bit | first iteration | 2.35 | 2.43 | 1.00 (0.92-1.13) |
| 3icm Ks8d4c7h2s 16bit | a later iteration | 1.31 | 1.24 | 0.95 (0.93-0.96) |
| 3icm Ks8d4c7h2s 16bit | a check | 1.64 | 1.53 | 0.93 (0.88-1.00) |

Flops and the tuned and portable builds:

| spot | part | stage1 (ms) | new (ms) | ratio |
|---|---|---|---|---|
| hu Kh7d2c 16bit | first iteration | 1080.57 | 266.03 | 0.24 (0.23-0.26) |
| hu Kh7d2c 16bit | a later iteration | 272.84 | 285.81 | 0.98 (0.86-1.16) |
| hu Kh7d2c 16bit | a check | 227.51 | 227.72 | 0.99 (0.94-1.06) |
| hu Kh7d2c f32 | first iteration | 1772.55 | 284.74 | 0.16 (0.15-0.18) |
| hu Kh7d2c f32 | a later iteration | 267.07 | 275.59 | 1.01 (0.92-1.09) |
| hu Kh7d2c f32 | a check | 239.44 | 244.96 | 1.02 (0.86-1.17) |
| hu Th9h6c 16bit | first iteration | 663.73 | 176.01 | 0.27 (0.25-0.29) |
| hu Th9h6c 16bit | a later iteration | 171.36 | 184.35 | 1.10 (1.00-1.15) |
| hu Th9h6c 16bit | a check | 143.92 | 136.34 | 1.00 (0.92-1.11) |
| hu Qh9h4h compact | first iteration | 147.83 | 69.64 | 0.45 (0.44-0.47) |
| hu Qh9h4h compact | a later iteration | 83.18 | 84.74 | 1.03 (1.00-1.08) |
| hu Qh9h4h compact | a check | 70.02 | 65.68 | 0.96 (0.92-1.02) |
| 3way Ks8d4c 16bit | first iteration | 1572.32 | 763.28 | 0.47 (0.45-0.53) |
| 3way Ks8d4c 16bit | a later iteration | 669.43 | 597.07 | 0.90 (0.84-0.95) |
| 3way Ks8d4c 16bit | a check | 1474.66 | 1404.75 | 0.90 (0.90-1.01) |

The 1.10 for later iterations of `hu Th9h6c 16bit` (6 rounds of 7 iterations) did not repeat: 12 rounds of 14 iterations gave 0.99
(section 1, second table).

The flop tables of `results/cpu_speed_2026-12-23` timed 4 iterations, the first included. That iteration's page faults were the same before
and after stage1, so those ratios understate what stage1 gains on a long flop solve (its full solve: 0.65).

Tuned build (`target-cpu=native` without gathers):

| spot | part | stage1 (ms) | new (ms) | ratio |
|---|---|---|---|---|
| hu Kh7d2c5s 16bit | first iteration | 27.19 | 13.04 | 0.46 (0.42-0.51) |
| hu Kh7d2c5s 16bit | a later iteration | 4.80 | 4.78 | 1.00 (0.97-1.02) |
| hu Kh7d2c5s 16bit | a check | 3.50 | 3.31 | 0.89 (0.88-1.05) |
| 3icm Ks8d4c7h 16bit | first iteration | 208.84 | 146.64 | 0.71 (0.70-0.76) |
| 3icm Ks8d4c7h 16bit | a later iteration | 120.64 | 116.83 | 0.96 (0.96-1.00) |
| 3icm Ks8d4c7h 16bit | a check | 256.16 | 243.24 | 0.93 (0.90-1.01) |

Portable build (SSE2: only huge pages apply):

| spot | part | stage1 (ms) | new (ms) | ratio |
|---|---|---|---|---|
| hu Kh7d2c5s 16bit | first iteration | 33.88 | 16.88 | 0.51 (0.42-0.57) |
| hu Kh7d2c5s 16bit | a later iteration | 9.69 | 9.84 | 1.02 (0.94-1.03) |
| hu Kh7d2c5s 16bit | a check | 4.48 | 4.44 | 1.03 (1.01-1.06) |
| 3icm Ks8d4c7h 16bit | first iteration | 268.94 | 196.76 | 0.71 (0.62-0.86) |
| 3icm Ks8d4c7h 16bit | a later iteration | 158.37 | 161.42 | 1.01 (0.93-1.11) |
| 3icm Ks8d4c7h 16bit | a check | 308.66 | 321.04 | 1.05 (0.97-1.11) |

## 3. Profile-guided build (dropped)

Trained on seven spots other than those timed. On stage1 it helped the ICM and 3-way kernels and not the heads-up ones. Comparing
the two builds' code led to section 2: the profile had made the compiler vectorise the loops it had left scalar. With that fixed in the source,
the profile adds nothing (`new+pgo` against `new` below). results/speed_pass_2026-12-17 had measured it for the whole program on an M3:
Monte Carlo 9-14 % faster, postflop 3-14 % slower, not adopted. So no build option was added. It would cost two extra full
builds, a training run and the `llvm-tools` component per platform and release.

Before section 2:

| spot | part | off (ms) | pgo (ms) | ratio |
|---|---|---|---|---|
| hu Kh7d2c5s f32 | first iteration | 43.64 | 44.87 | 1.04 (0.95-1.13) |
| hu Kh7d2c5s f32 | a later iteration | 4.49 | 4.43 | 0.99 (0.96-1.09) |
| hu Kh7d2c5s f32 | a check | 3.68 | 3.96 | 1.07 (0.97-1.17) |
| hu Kh7d2c5s 16bit | first iteration | 26.39 | 26.49 | 1.01 (0.92-1.07) |
| hu Kh7d2c5s 16bit | a later iteration | 5.24 | 5.36 | 1.02 (0.98-1.10) |
| hu Kh7d2c5s 16bit | a check | 3.57 | 3.77 | 0.99 (0.96-1.11) |
| hu Th9h6c2s compact | first iteration | 14.49 | 14.43 | 1.01 (0.96-1.02) |
| hu Th9h6c2s compact | a later iteration | 5.07 | 5.40 | 1.06 (0.99-1.08) |
| hu Th9h6c2s compact | a check | 3.48 | 3.98 | 1.12 (1.04-1.19) |
| hu Kh7d2c5s9h 16bit | first iteration | 0.27 | 0.26 | 0.99 (0.80-1.04) |
| hu Kh7d2c5s9h 16bit | a later iteration | 0.07 | 0.07 | 1.01 (0.98-1.13) |
| hu Kh7d2c5s9h 16bit | a check | 0.05 | 0.05 | 1.01 (0.99-1.02) |
| 3way Ks8d4c7h 16bit | first iteration | 165.67 | 165.60 | 0.99 (0.91-1.11) |
| 3way Ks8d4c7h 16bit | a later iteration | 86.04 | 83.54 | 0.94 (0.92-1.01) |
| 3way Ks8d4c7h 16bit | a check | 166.30 | 154.19 | 0.90 (0.83-0.98) |
| 3icm Ks8d4c7h 16bit | first iteration | 263.19 | 234.75 | 0.91 (0.81-1.04) |
| 3icm Ks8d4c7h 16bit | a later iteration | 151.03 | 129.61 | 0.88 (0.81-0.92) |
| 3icm Ks8d4c7h 16bit | a check | 314.93 | 282.39 | 0.87 (0.78-0.94) |

After it:

| spot | part | stage1 (ms) | new (ms) | ratio | new+pgo (ms) | ratio |
|---|---|---|---|---|---|---|
| hu Kh7d2c5s f32 | first iteration | 42.52 | 8.58 | 0.21 (0.19-0.21) | 7.93 | 0.19 (0.18-0.21) |
| hu Kh7d2c5s f32 | a later iteration | 4.11 | 4.11 | 1.03 (1.00-1.07) | 4.07 | 1.04 (0.98-1.07) |
| hu Kh7d2c5s f32 | a check | 3.29 | 3.31 | 1.00 (0.91-1.03) | 3.79 | 1.18 (1.09-1.20) |
| hu Kh7d2c5s 16bit | first iteration | 23.82 | 11.11 | 0.47 (0.43-0.54) | 11.69 | 0.50 (0.48-0.54) |
| hu Kh7d2c5s 16bit | a later iteration | 4.65 | 4.79 | 1.00 (0.97-1.05) | 4.76 | 0.99 (0.95-1.07) |
| hu Kh7d2c5s 16bit | a check | 3.28 | 3.36 | 0.96 (0.94-1.12) | 3.16 | 0.97 (0.88-1.03) |
| hu Th9h6c2s 16bit | first iteration | 23.23 | 11.24 | 0.50 (0.42-0.53) | 11.22 | 0.48 (0.45-0.49) |
| hu Th9h6c2s 16bit | a later iteration | 4.76 | 4.80 | 1.02 (0.98-1.09) | 4.82 | 1.01 (0.98-1.03) |
| hu Th9h6c2s 16bit | a check | 3.33 | 3.34 | 1.01 (0.99-1.06) | 3.32 | 1.02 (0.95-1.10) |
| hu Th9h6c2s compact | first iteration | 13.75 | 6.11 | 0.42 (0.38-0.44) | 6.04 | 0.45 (0.36-0.45) |
| hu Th9h6c2s compact | a later iteration | 5.02 | 5.16 | 1.01 (0.97-1.06) | 5.09 | 1.00 (0.95-1.10) |
| hu Th9h6c2s compact | a check | 3.86 | 3.60 | 0.98 (0.90-1.00) | 3.72 | 0.99 (0.96-1.06) |
| hu Kh7d2c5s9h 16bit | first iteration | 0.26 | 0.28 | 1.00 (0.97-1.13) | 0.28 | 1.08 (0.93-1.25) |
| hu Kh7d2c5s9h 16bit | a later iteration | 0.08 | 0.07 | 0.97 (0.90-1.02) | 0.09 | 1.05 (0.89-1.36) |
| hu Kh7d2c5s9h 16bit | a check | 0.05 | 0.06 | 1.02 (0.98-1.04) | 0.07 | 1.21 (0.95-1.52) |
| 3way Ks8d4c7h 16bit | first iteration | 185.19 | 114.56 | 0.62 (0.60-0.65) | 115.00 | 0.64 (0.62-0.68) |
| 3way Ks8d4c7h 16bit | a later iteration | 96.85 | 94.47 | 0.97 (0.95-0.99) | 92.19 | 0.98 (0.93-1.08) |
| 3way Ks8d4c7h 16bit | a check | 181.69 | 172.99 | 0.98 (0.89-1.05) | 173.76 | 1.02 (0.87-1.08) |
| 3way Th9h6c2s 16bit | first iteration | 151.78 | 97.63 | 0.67 (0.61-0.70) | 87.98 | 0.60 (0.54-0.66) |
| 3way Th9h6c2s 16bit | a later iteration | 83.85 | 82.65 | 0.95 (0.93-0.97) | 82.06 | 0.98 (0.98-0.98) |
| 3way Th9h6c2s 16bit | a check | 150.21 | 143.86 | 0.93 (0.92-0.97) | 135.76 | 0.90 (0.88-0.93) |
| 3way 8d8c3hKs f32 | first iteration | 190.76 | 98.43 | 0.52 (0.46-0.55) | 91.94 | 0.48 (0.47-0.50) |
| 3way 8d8c3hKs f32 | a later iteration | 76.00 | 75.44 | 1.01 (0.97-1.05) | 73.43 | 0.98 (0.95-1.02) |
| 3way 8d8c3hKs f32 | a check | 147.86 | 142.20 | 0.92 (0.89-0.98) | 141.88 | 0.95 (0.94-1.00) |
| 3icm Ks8d4c7h 16bit | first iteration | 230.50 | 140.13 | 0.63 (0.59-0.71) | 143.31 | 0.66 (0.60-0.72) |
| 3icm Ks8d4c7h 16bit | a later iteration | 123.91 | 117.03 | 0.91 (0.87-1.00) | 113.68 | 0.92 (0.87-0.96) |
| 3icm Ks8d4c7h 16bit | a check | 255.59 | 229.65 | 0.88 (0.86-1.03) | 224.77 | 0.88 (0.85-0.91) |
| 3icm Th9h6c2s 16bit | first iteration | 221.93 | 132.74 | 0.63 (0.59-0.64) | 132.78 | 0.66 (0.56-0.73) |
| 3icm Th9h6c2s 16bit | a later iteration | 119.34 | 108.38 | 0.92 (0.90-0.94) | 111.25 | 0.95 (0.93-1.02) |
| 3icm Th9h6c2s 16bit | a check | 255.99 | 227.40 | 0.88 (0.84-0.89) | 224.07 | 0.88 (0.87-0.90) |
| 3icm Ks8d4c7h2s 16bit | first iteration | 2.35 | 2.43 | 1.00 (0.92-1.13) | 2.51 | 1.06 (0.98-1.09) |
| 3icm Ks8d4c7h2s 16bit | a later iteration | 1.31 | 1.24 | 0.95 (0.93-0.96) | 1.24 | 0.95 (0.92-0.99) |
| 3icm Ks8d4c7h2s 16bit | a check | 1.64 | 1.53 | 0.93 (0.88-1.00) | 1.62 | 0.95 (0.93-0.97) |

## 4. Software prefetch (dropped)

Two forms: a decision's strategy sums while its strategy is computed (they are needed on the way up), and the next decision's regrets.
Neither moved anything. With stage1's phases a river's rows are read straight through the arena, which the processor already
predicts, and a river's rows stay in the cache between the way down and up. The profile of 2026-12-20 that suggested
prefetching was taken on the older recursive walk. `pfsum` is the first form; `hp+pf` is huge pages with both.

| spot | part | off (ms) | hp (ms) | ratio | pfsum (ms) | ratio | hp+pf (ms) | ratio |
|---|---|---|---|---|---|---|---|---|
| hu Kh7d2c 16bit | first iteration | 1183.32 | 323.24 | 0.27 (0.26-0.30) | 1254.66 | 1.05 (0.99-1.11) | 314.84 | 0.28 (0.26-0.29) |
| hu Kh7d2c 16bit | a later iteration | 328.45 | 328.26 | 0.98 (0.96-1.01) | 332.64 | 1.00 (0.95-1.11) | 313.20 | 0.97 (0.91-0.99) |
| hu Kh7d2c 16bit | a check | 262.04 | 244.47 | 0.90 (0.86-0.99) | 267.58 | 1.00 (0.92-1.04) | 238.13 | 0.93 (0.87-0.99) |
| hu Kh7d2c5s f32 | first iteration | 46.41 | 9.48 | 0.21 (0.20-0.22) | 45.43 | 1.02 (0.98-1.20) | 9.40 | 0.20 (0.20-0.23) |
| hu Kh7d2c5s f32 | a later iteration | 4.40 | 4.33 | 1.01 (0.92-1.04) | 4.58 | 1.06 (0.92-1.14) | 4.62 | 1.05 (0.95-1.12) |
| hu Kh7d2c5s f32 | a check | 3.59 | 3.48 | 0.98 (0.91-1.04) | 3.76 | 1.00 (0.97-1.14) | 3.60 | 1.00 (0.87-1.06) |

## 5. Unchecked reads and padded tables (dropped)

The heads-up lane kernels have three bounds checks in all, outside the inner loops. The 3-way kernels have dozens, some per row entry. Two
ways to remove them were tried: `get_unchecked` in the four inner loops, and tables padded to 64 cards and 2048 combos with masked
indices, which need no check and no `unsafe`. Alone, unchecked reads gave ICM 5-7 %, but that came from the same scalar loops: once section 2 is in,
they give no consistent gain (0.97 and 0.93 on one board, 1.02 and 0.95 on another, 1.13 on a flop). The kernels keep their checks.

Unchecked reads alone, against stage1:

| spot | part | off (ms) | unchecked (ms) | ratio |
|---|---|---|---|---|
| 3way Ks8d4c7h 16bit | first iteration | 175.46 | 169.55 | 1.00 (0.89-1.06) |
| 3way Ks8d4c7h 16bit | a later iteration | 91.55 | 89.53 | 0.99 (0.92-1.11) |
| 3way Ks8d4c7h 16bit | a check | 174.99 | 165.93 | 0.98 (0.94-1.05) |
| 3icm Ks8d4c7h 16bit | first iteration | 279.77 | 267.32 | 0.98 (0.85-1.07) |
| 3icm Ks8d4c7h 16bit | a later iteration | 157.90 | 150.80 | 0.92 (0.89-1.01) |
| 3icm Ks8d4c7h 16bit | a check | 333.17 | 310.13 | 0.95 (0.88-0.96) |
| 3way Th9h6c2s 16bit | first iteration | 220.64 | 224.88 | 1.07 (0.96-1.12) |
| 3way Th9h6c2s 16bit | a later iteration | 131.74 | 131.59 | 0.97 (0.92-1.04) |
| 3way Th9h6c2s 16bit | a check | 234.54 | 235.44 | 1.00 (0.95-1.03) |

On top of the AVX registers (`vec`), first set of spots:

| spot | part | off (ms) | vec (ms) | ratio | vec+unchecked (ms) | ratio |
|---|---|---|---|---|---|---|
| 3way Ks8d4c7h 16bit | first iteration | 172.36 | 161.64 | 0.96 (0.92-1.02) | 159.28 | 0.95 (0.90-0.98) |
| 3way Ks8d4c7h 16bit | a later iteration | 84.04 | 81.47 | 1.00 (0.95-1.02) | 79.43 | 0.97 (0.93-1.00) |
| 3way Ks8d4c7h 16bit | a check | 153.62 | 153.03 | 0.98 (0.92-1.02) | 149.81 | 0.93 (0.89-0.97) |
| 3icm Ks8d4c7h 16bit | first iteration | 251.61 | 228.71 | 0.94 (0.85-1.08) | 226.15 | 0.90 (0.89-0.93) |
| 3icm Ks8d4c7h 16bit | a later iteration | 138.23 | 121.57 | 0.88 (0.85-0.92) | 121.36 | 0.87 (0.84-0.93) |
| 3icm Ks8d4c7h 16bit | a check | 289.44 | 252.49 | 0.92 (0.79-0.98) | 247.16 | 0.85 (0.80-0.92) |

Second set:

| spot | part | vec (ms) | vec+unchecked (ms) | ratio |
|---|---|---|---|---|
| 3way Th9h6c2s 16bit | first iteration | 153.56 | 156.26 | 1.07 (0.92-1.18) |
| 3way Th9h6c2s 16bit | a later iteration | 82.62 | 86.50 | 1.02 (0.94-1.13) |
| 3way Th9h6c2s 16bit | a check | 146.16 | 144.73 | 0.94 (0.94-0.97) |
| 3icm Th9h6c2s 16bit | first iteration | 211.72 | 215.96 | 0.97 (0.92-1.02) |
| 3icm Th9h6c2s 16bit | a later iteration | 117.99 | 117.79 | 0.96 (0.93-1.00) |
| 3icm Th9h6c2s 16bit | a check | 240.68 | 244.95 | 0.99 (0.96-1.06) |
| 3way Ks8d4c 16bit | first iteration | 1500.82 | 1595.67 | 1.09 (1.03-1.17) |
| 3way Ks8d4c 16bit | a later iteration | 609.81 | 639.54 | 1.13 (0.95-1.17) |
| 3way Ks8d4c 16bit | a check | 1272.34 | 1374.84 | 1.06 (0.95-1.14) |

Padded tables (`safe_idx`), and with AVX registers (`vec`):

| spot | part | off (ms) | safe_idx (ms) | ratio | vec (ms) | ratio |
|---|---|---|---|---|---|---|
| 3way Ks8d4c7h 16bit | first iteration | 184.23 | 185.20 | 1.04 (0.92-1.16) | 189.18 | 1.02 (0.93-1.04) |
| 3way Ks8d4c7h 16bit | a later iteration | 93.76 | 99.02 | 1.04 (0.98-1.08) | 95.75 | 0.98 (0.96-1.08) |
| 3way Ks8d4c7h 16bit | a check | 186.24 | 190.39 | 1.03 (0.98-1.10) | 179.96 | 0.99 (0.93-1.05) |
| 3icm Ks8d4c7h 16bit | first iteration | 286.85 | 277.86 | 0.97 (0.91-1.04) | 248.37 | 0.88 (0.80-0.92) |
| 3icm Ks8d4c7h 16bit | a later iteration | 166.51 | 167.67 | 1.05 (0.94-1.07) | 144.41 | 0.87 (0.82-0.89) |
| 3icm Ks8d4c7h 16bit | a check | 360.10 | 348.73 | 0.96 (0.91-1.12) | 301.06 | 0.85 (0.78-0.90) |
| hu Kh7d2c5s f32 | first iteration | 43.00 | 44.37 | 1.00 (0.97-1.05) | 42.92 | 0.98 (0.93-1.01) |
| hu Kh7d2c5s f32 | a later iteration | 4.30 | 4.28 | 0.97 (0.92-1.04) | 4.36 | 0.99 (0.95-1.06) |
| hu Kh7d2c5s f32 | a check | 3.65 | 3.62 | 0.99 (0.91-1.14) | 3.49 | 1.00 (0.86-1.07) |

## How it is checked

- `simd::tests::vector_lanes_match_the_arrays`: the AVX operations against the arrays, bit for bit, on random numbers with zeros of both
  signs, infinities and subnormals. `river::tests` (both engines) run the kernels through them.
- `arena_fast::tests::a_big_arena_asks_for_huge_pages`: the kernel's own record of the mapping (`/proc/self/smaps`) carries the advice.
- Unsafe gate: 8 new sites (`simd::avx`, `arena::ask_huge_pages`), listed in `safety/unsafe_sites.toml`; `check-arch.sh --strict` 0 violations.
- AddressSanitizer (nightly, AVX build): the arena, simd, river and sweep tests pass. Miri: the arena tests pass; the AVX module and
  `madvise` are compiled out there.
- theta-postflop's whole suite passes on the portable and on the x86-64-v3 build (188 library tests each and the integration tests).
  theta-api's `golden_api`, `multiway_*`, `postflop_*`, `study_postflop` and `audit_postflop` pass on the x86-64-v3 build, no golden
  re-recorded. The `checked-kernels` build passes the arena, simd and river tests. No new clippy warnings.

## Merged with the reviewed first stage (2026-12-24)

This branch now contains `theta-cpu-speed-1223` as reviewed (67bbcbfa: at most 256 rows per river phase, the phases off by default on arm64). The timings
here were taken before that merge. Checked on a merge
whose engine code is this branch's at ace5f297 (only a test's inputs and formatting differ), x86-64-v3 unless said otherwise:

- `examples/phase_bits`, seeds 4001-4900 (random spots: 2-4 players, chip EV and ICM, dead pot, no ante modelled): the build of 2359bb3f, the merge, and the merge
  with `THETA_RIVER_PHASES=0` give the same bits on 845; 55 skipped (over 6 s in the base build); none differ.
- `examples/cpu_speed`: all 49 set-ups in the `raw/` folders of both stages give their stored fingerprints.
- theta-postflop: 260 tests pass on the v3 and on the portable build. theta-api's golden, multiway, postflop, bunching, nodelock, lock, exploit, study_postflop and audit_postflop
  suites: 132 pass, 9 ignored, no golden re-recorded.
- `check-arch.sh --strict`: 0 violations.

## Measurements

**Machine:** the shared cloud VM of stage1 (4 vCPU Intel Sapphire Rapids, 15 GB, Linux 6.18, huge pages set to `madvise`), 4 threads, x86-64-v3 unless
said otherwise. Arms run in rotated order, a fresh process each. Ratios are medians of the pairs of a round, the middle half in brackets: a
difference under about 3 % on one row is noise. **Spots and ante structure:** as in `results/cpu_speed_2026-12-23` (heads-up: no ante, dead pot of 1000;
3-way: pot 9 bb with a 1 bb BB ante on top of the stack). `pf_perf` spots: pot 1000, no ante. `raw/exp_*` come from
throwaway builds whose switches are not in the code: `off` there is stage1.

    RUSTFLAGS="-C target-cpu=x86-64-v3" cargo build --release -p theta-postflop --example cpu_speed --example pf_perf
    python3 rotate.py 9 out.jsonl hu:Kh7d2c5s:16bit:60:20 3icm:Ks8d4c7h:16bit:4:2 -- stage1=A/cpu_speed new=B/cpu_speed
    python3 tables.py out.jsonl stage1 new
    PF_PERF_COMPRESS=1 pf_perf flop_small        # to 0.3 % of the pot

A build of stage1 needs this branch's `examples/cpu_speed.rs` (it times the first iteration apart).
