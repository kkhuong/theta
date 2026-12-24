# CPU postflop speed on arm64 and Apple silicon (2026-12-24, branch theta-cpu-speed-arm64)

Base: 2359bb3fa. Built on `theta-cpu-speed-1223` at 67bbcbfaa ([`../cpu_speed_2026-12-23`](../cpu_speed_2026-12-23/README.md): river subtrees
walked in phases, terminals valued several at a time). **Every answer keeps the same bits.** No new `unsafe`, no intrinsics.

**Result.** The phases win on Apple silicon on every spot timed, and this branch makes them faster. Time of the new build with the phases on / time of the base,
medians of paired runs:

| spots (no checks were timed on the 3-way flop) | Apple M1 runner: iterations | checks | arm64 Linux: iterations | checks |
|---|---|---|---|---|
| 2-way turns, f32 (1 texture) | 0.71-0.80 | 0.70 | 0.81-0.83 | 0.74-0.76 |
| 2-way turns, 16-bit (4 textures) | 0.66-0.70 | 0.65-0.72 | 0.67-0.70 | 0.72-0.74 |
| 2-way turn, compact | 0.75-0.76 | 0.73-0.76 | 0.80-0.81 | 0.78-0.79 |
| 2-way flops, f32 (1) / 16-bit (2) | 0.85 / 0.69-0.83 | 0.68-0.75 | 0.92-0.93 / 0.77-0.80 | 0.82-0.83 |
| 3-way turns, chip EV (2) | 0.45-0.53 | 0.38-0.40 | 0.49-0.52 | 0.43-0.44 |
| 3-way turn, ICM (1) | 0.48 | 0.44 | 0.52-0.53 | 0.48 |
| 3-way flop (1) | 0.70-0.73 | - | 0.74 | - |

Each range is the lowest and highest median over the spots and over one thread and all threads (3 on the M1, 4 on Linux).

**Defaults.** The phases are **on** on every target (`kernel::PHASES_DEFAULT`), on Apple silicon since the M3 Pro run of 2026-12-24 (the owner's decision; section "M3 Pro"). The M1 runner
was faster with them on every spot too, but it is a noisy virtual machine without efficiency cores, so it did not decide. `THETA_RIVER_PHASES=0` turns them off, with the same answers.

**x86-64** keeps its bits, its default and its four lanes. 2-way is level; the 3-way kernels got faster too (table below).

## What the runners can and cannot show

- **Apple:** GitHub's `macos-15` runner, "Apple M1 (Virtual)", 3 cores, 7 GB, shared. Single runs of one binary differ by 2x and more. The base against a copy of
  itself (run t1, 8 rounds): medians of the iterations 0.99-1.09 on one thread, 0.81-1.03 on three. Read medians and quartiles, not single rounds.
- **They cannot show** what an M3 Pro does: 5 performance and 6 efficiency cores sharing one solve, other caches and memory bandwidth, a newer core.
- **arm64 Linux:** `ubuntu-24.04-arm`, 4 cores, Neoverse N2 or V3 (the runner picks one). The base against itself: 0.99-1.00.

## What changed

1. **3-way kernels: products kept per strength class** (`multiway/lanes.rs`, `two_way` and `sweep_u`). For every hand, each row entry worked out again which class
   (weaker, tied, stronger) two opponent combos are in, and their reach times payoff. A combo changes class at most twice in a sweep, so the products are now
   kept by combo and updated at the change. The same products, added in the same order.
2. **ICM kernel `folded_showdown`:** two payoff mixtures per row entry depend only on the opponent's combo, or on the strength group and one card. Each is
   now worked out once (the kernel: 0.54 of the instructions, callgrind on x86). `semi` keeps one difference per group the same way.
3. **Eight lanes on arm64 when at least six terminals wait** (`simd::v::batches`), for the 2-way and the 3-way chip-EV kernels; otherwise four.
4. **The running total in a register** (2-way `showdowns`): the compiler stored and reloaded it for every hand.
5. **Lanes unpacked four at a time** (`simd::v::lanes_to`): one `ld4` for 16 values, where the compiler made a scalar load and store per value.

No intrinsics and no new `unsafe`: the generated arm64 code of these kernels, of regret matching, of the updates and of the 16-bit rows was already NEON vector code.
It has no fused multiply-add but the `mul_add` the exact dither asks for.

## Tried and dropped

| idea | measured | verdict |
|---|---|---|
| Eight lanes for every kernel and every batch of five or more (run t5) | 3-way flop 0.92 against 0.73 with four (Neoverse N2, one thread), 0.93 against 0.70 (M1). ICM turn 0.55 against 0.53 (N2, one thread), 0.47-0.50 against 0.48-0.55 (M1) | small batches waste lanes: hence the rule of six, and four for the ICM kernels |
| 2-way all-in runouts in lanes | not tried here | the single sweep is still 24 % of a flop's time on the M1, but lanes gain more on x86 and batching the runouts gained nothing there (`../cpu_speed_2026-12-23`) |
| Prefetch, unchecked reads, profile-guided build | not tried here | no gain on x86 (branch `theta-cpu-micro`) |

## Where the time goes on Apple silicon

`sample` on the M1 runner, one thread, phases on, before changes 1, 2, 3 and 5 (run t2). Share of the samples listed (time spent waiting left out):

| solve | largest shares |
|---|---|
| 2-way turn Kh7d2c5s, 16-bit | showdown lanes 27 %, regret matching 8 %, single showdown sweep 7 %, sums encoded 6 %, updates 6 %, packing and unpacking lanes 6 %, fold from a showdown's sums 5 % |
| 2-way flop Kh7d2c, 16-bit | single showdown sweep 24 % (all-in runouts), showdown lanes 18 %, regret matching 7 %, sums encoded 6 %, updates 5 % |
| 3-way turn Ks8d4c7h, chip EV | `two_way` 47 %, `sweep_u` about 23 %, single kernels 8 % |
| 3-way turn Ks8d4c7h, ICM | `two_way` 27 %, `semi` 24 %, `folded_showdown` 9 %, the tables of those two 9 %, single kernels 5 % |

What is left to gain there is mostly the single showdown sweep on flops and the 3-way kernels themselves.

## How it is checked

- **Random whole solves** (`examples/phase_bits.rs`: 2 to 4 players, every storage and variant, rake, ICM, nodelocks, bunching weights): seeds 6001-6800 on a real arm64 machine (Linux), base,
  phases on and phases off: **800 of 800 the same**, none skipped. x86, base against new: seeds 6001-6083 the same; an earlier state of this branch (before eight lanes) 5001-5400 the same.
- Every timed run hashes its solve: one fingerprint per spot, whatever the build, machine, thread count or round (x86 and arm64 alike where the iterations agree).
- **Tests:** each lane against its own single call for 2, 4 and 8 lanes; the phases against the node-by-node walk with both widths on every target; `batches`. theta-postflop's
  library tests pass natively on arm64 Linux (190) and its whole suite on x86; `golden_api` (6) and `multiway_correctness` (27) of theta-api pass, no golden re-recorded.
- **Planted bugs** (17, one at a time, the unit tests and `river_phases`; the first 14 before eight lanes): 15 caught: products not moved at a class change (four), tables not
  cleaned (two), wrong card, wrong group, wrong side's payoffs, ties not taken off, stale total, two rows swapped, a lane of eight lost (three). Missed: (a) a cleanup of `both`, which turned out to be needless and was removed; (b) two products
  subtracted in the other order, which changes only the last bit of an f64 that is then rounded to f32.
- `check-arch.sh --strict`: 0 violations.
- **Not run:** Miri, Kani (no nightly toolchain; no `unsafe` added), the tests on macOS (public CI does that), Windows arm64, the full workspace suite, `check-docs.sh` (needs a release build of
  `theta`; no operation or command changed), Metal.

## Measurements

`ab.mjs`: every round runs every build once, a fresh process each, in rotating order. A cell is the median of new / base in the same round (quartiles; lowest-highest), then the rounds faster than the
base. Plain release builds (fat LTO, no `RUSTFLAGS`, rustc stable of the runner). Builds: **off** = this branch, `THETA_RIVER_PHASES=0` (what Apple silicon ran by default until 2026-12-24);
**four** = phases on, before change 3; **on** = phases on, the final engine. Spots, menus and stacks: `examples/cpu_speed.rs`.

**Ante and model.** `hu`: chip EV, no ante (the pot is dead money at the root): BB against a BTN open, pot 1000, 2000 behind on turns, 3500 on flops. `3way`: chip EV; BB, CO, BTN, pot 9 bb
(3 x 2.5 bb, SB 0.5 dead, BB ante 1 bb on top of the stack), 97.5 bb behind. `3icm`: ICM (Malmuth-Harville), the same pot and ante, 21 / 16 / 31 bb behind, six left (others 20 / 15 / 50),
payouts 40 / 25 / 15 / 10 / 6 / 4.

### Apple M1 (virtual), run t6: iterations

| spot | storage | threads | base s | off | four | on | bits |
|---|---|---|---|---|---|---|---|
| 3icm Ks8d4c7h | 16bit | 1 | 0.66 | **1.03** (0.99-1.15; 0.96-1.23) 4/10 | **0.48** (0.48-0.51; 0.47-0.64) 10/10 | **0.48** (0.45-0.50; 0.43-0.76) 10/10 | same |
| 3way Ks8d4c | 16bit | 1 | 2.27 | **0.97** (0.96-0.98; 0.94-1.00) 8/8 | **0.69** (0.67-0.73; 0.65-0.76) 8/8 | **0.70** (0.68-0.71; 0.67-0.74) 8/8 | same |
| 3way Ks8d4c7h | 16bit | 1 | 0.46 | **1.01** (0.96-1.05; 0.86-1.19) 4/10 | **0.51** (0.46-0.66; 0.40-0.97) 10/10 | **0.53** (0.44-0.57; 0.38-0.64) 10/10 | same |
| 3way Th9h6c2s | 16bit | 1 | 0.48 | **0.93** (0.88-1.01; 0.84-1.08) 7/10 | **0.52** (0.44-0.60; 0.40-0.73) 10/10 | **0.52** (0.38-0.65; 0.34-0.77) 10/10 | same |
| hu 8d8c3hKs | 16bit | 1 | 0.77 | **0.89** (0.84-0.93; 0.64-1.27) 18/20 | **0.69** (0.64-0.79; 0.47-1.23) 19/20 | **0.67** (0.64-0.73; 0.53-0.90) 20/20 | same |
| hu Kh7d2c | f32 | 1 | 1.75 | **1.04** (0.98-1.10; 0.64-1.32) 2/8 | **0.79** (0.69-0.88; 0.55-1.08) 7/8 | **0.85** (0.76-0.88; 0.55-0.90) 8/8 | same |
| hu Kh7d2c | 16bit | 1 | 1.77 | **0.88** (0.81-0.90; 0.69-0.93) 8/8 | **0.84** (0.77-0.87; 0.65-1.05) 7/8 | **0.83** (0.79-0.87; 0.73-0.90) 8/8 | same |
| hu Kh7d2c5s | f32 | 1 | 1.00 | **1.02** (0.86-1.12; 0.65-1.43) 10/20 | **0.79** (0.70-0.84; 0.57-1.17) 18/20 | **0.71** (0.66-0.80; 0.50-1.36) 18/20 | same |
| hu Kh7d2c5s | 16bit | 1 | 1.15 | **0.84** (0.79-1.06; 0.68-1.28) 14/20 | **0.66** (0.57-0.80; 0.50-1.12) 19/20 | **0.68** (0.58-0.78; 0.52-0.88) 20/20 | same |
| hu Kh7d2c5s | compact | 1 | 1.08 | **1.01** (0.93-1.05; 0.75-1.21) 10/20 | **0.78** (0.72-0.82; 0.59-1.06) 18/20 | **0.75** (0.72-0.78; 0.54-1.30) 19/20 | same |
| hu Qh9h4h2c | 16bit | 1 | 0.77 | **0.91** (0.79-0.98; 0.67-1.19) 16/20 | **0.70** (0.67-0.80; 0.56-0.95) 20/20 | **0.69** (0.65-0.76; 0.52-0.92) 20/20 | same |
| hu Th9h6c | 16bit | 1 | 1.02 | **0.86** (0.81-0.88; 0.70-0.91) 8/8 | **0.74** (0.71-0.76; 0.62-0.94) 8/8 | **0.76** (0.71-0.79; 0.61-0.85) 8/8 | same |
| hu Th9h6c2s | 16bit | 1 | 1.13 | **0.85** (0.81-0.88; 0.63-1.00) 20/20 | **0.68** (0.65-0.75; 0.46-1.18) 19/20 | **0.67** (0.64-0.74; 0.58-0.93) 20/20 | same |
| 3icm Ks8d4c7h | 16bit | 3 | 0.21 | **0.99** (0.97-1.00; 0.72-1.09) 7/10 | **0.52** (0.50-0.54; 0.36-0.56) 10/10 | **0.48** (0.46-0.49; 0.35-0.50) 10/10 | same |
| 3way Ks8d4c | 16bit | 3 | 1.06 | **0.98** (0.89-1.03; 0.70-1.11) 4/8 | **0.66** (0.54-0.76; 0.52-0.94) 8/8 | **0.73** (0.62-0.77; 0.53-0.79) 8/8 | same |
| 3way Ks8d4c7h | 16bit | 3 | 0.14 | **0.99** (0.99-1.03; 0.90-1.63) 6/10 | **0.50** (0.49-0.59; 0.41-0.76) 10/10 | **0.45** (0.45-0.49; 0.37-0.56) 10/10 | same |
| 3way Th9h6c2s | 16bit | 3 | 0.14 | **1.00** (0.99-1.02; 0.79-1.12) 5/10 | **0.50** (0.49-0.54; 0.40-0.71) 10/10 | **0.45** (0.45-0.45; 0.36-0.61) 10/10 | same |
| hu 8d8c3hKs | 16bit | 3 | 0.30 | **0.86** (0.80-0.89; 0.61-1.00) 19/20 | **0.69** (0.64-0.71; 0.35-0.75) 20/20 | **0.68** (0.64-0.70; 0.49-0.73) 20/20 | same |
| hu Kh7d2c | f32 | 3 | 0.60 | **1.04** (0.99-1.05; 0.86-1.29) 3/8 | **0.90** (0.84-0.91; 0.79-1.07) 7/8 | **0.85** (0.83-0.89; 0.77-0.91) 8/8 | same |
| hu Kh7d2c | 16bit | 3 | 0.73 | **0.84** (0.79-0.88; 0.66-0.94) 8/8 | **0.70** (0.67-0.74; 0.55-1.06) 7/8 | **0.69** (0.67-0.78; 0.58-0.96) 8/8 | same |
| hu Kh7d2c5s | f32 | 3 | 0.30 | **0.99** (0.97-1.03; 0.73-1.38) 11/20 | **0.79** (0.76-0.82; 0.58-1.01) 19/20 | **0.80** (0.75-0.83; 0.59-1.06) 19/20 | same |
| hu Kh7d2c5s | 16bit | 3 | 0.37 | **0.86** (0.82-0.91; 0.58-1.05) 19/20 | **0.70** (0.67-0.72; 0.46-1.15) 19/20 | **0.70** (0.67-0.71; 0.59-0.93) 20/20 | same |
| hu Kh7d2c5s | compact | 3 | 0.42 | **0.98** (0.92-1.02; 0.64-1.30) 12/20 | **0.75** (0.72-0.82; 0.61-0.97) 20/20 | **0.76** (0.74-0.82; 0.60-0.95) 20/20 | same |
| hu Qh9h4h2c | 16bit | 3 | 0.30 | **0.88** (0.78-0.94; 0.66-1.37) 18/20 | **0.68** (0.65-0.75; 0.59-1.22) 18/20 | **0.66** (0.62-0.72; 0.58-1.06) 19/20 | same |
| hu Th9h6c | 16bit | 3 | 0.44 | **0.87** (0.84-0.91; 0.77-1.23) 7/8 | **0.79** (0.74-0.96; 0.71-0.97) 8/8 | **0.75** (0.73-0.79; 0.69-0.94) 8/8 | same |
| hu Th9h6c2s | 16bit | 3 | 0.39 | **0.86** (0.83-0.92; 0.61-1.13) 17/20 | **0.70** (0.67-0.74; 0.51-0.96) 20/20 | **0.68** (0.66-0.70; 0.60-0.75) 20/20 | same |

### Apple M1 (virtual), run t6: exploitability checks

| spot | storage | threads | base s | off | four | on | bits |
|---|---|---|---|---|---|---|---|
| 3icm Ks8d4c7h | 16bit | 1 | 1.38 | **0.99** (0.98-1.03; 0.88-1.06) 6/10 | **0.48** (0.45-0.49; 0.43-0.50) 10/10 | **0.44** (0.43-0.46; 0.41-0.53) 10/10 | same |
| 3way Ks8d4c7h | 16bit | 1 | 0.93 | **1.02** (0.98-1.05; 0.78-1.09) 3/10 | **0.44** (0.39-0.48; 0.34-0.55) 10/10 | **0.38** (0.36-0.41; 0.31-0.44) 10/10 | same |
| 3way Th9h6c2s | 16bit | 1 | 0.90 | **1.01** (1.00-1.02; 0.95-1.23) 3/10 | **0.42** (0.42-0.46; 0.38-0.49) 10/10 | **0.39** (0.37-0.42; 0.35-0.43) 10/10 | same |
| hu 8d8c3hKs | 16bit | 1 | 0.25 | **0.99** (0.92-1.08; 0.47-2.31) 11/20 | **0.66** (0.59-0.70; 0.42-0.83) 20/20 | **0.65** (0.61-0.70; 0.44-1.23) 18/20 | same |
| hu Kh7d2c | f32 | 1 | 1.08 | **1.02** (0.99-1.13; 0.92-1.52) 4/8 | **0.68** (0.64-0.74; 0.56-0.84) 8/8 | **0.68** (0.67-0.85; 0.63-0.91) 8/8 | same |
| hu Kh7d2c | 16bit | 1 | 0.93 | **0.97** (0.93-1.00; 0.80-1.31) 6/8 | **0.77** (0.72-0.82; 0.68-1.05) 7/8 | **0.75** (0.74-0.80; 0.70-0.89) 8/8 | same |
| hu Kh7d2c5s | f32 | 1 | 0.39 | **1.09** (0.93-1.18; 0.59-2.71) 8/20 | **0.68** (0.58-0.88; 0.41-1.14) 19/20 | **0.70** (0.56-0.90; 0.38-1.51) 18/20 | same |
| hu Kh7d2c5s | 16bit | 1 | 0.36 | **1.05** (0.81-1.20; 0.57-1.61) 7/20 | **0.72** (0.62-0.85; 0.44-1.19) 19/20 | **0.72** (0.61-0.92; 0.40-1.45) 16/20 | same |
| hu Kh7d2c5s | compact | 1 | 0.26 | **1.01** (0.98-1.10; 0.75-1.50) 9/20 | **0.83** (0.77-0.91; 0.60-1.26) 18/20 | **0.73** (0.69-0.79; 0.55-1.31) 18/20 | same |
| hu Qh9h4h2c | 16bit | 1 | 0.26 | **0.98** (0.89-1.05; 0.65-1.86) 13/20 | **0.69** (0.63-0.81; 0.57-1.10) 19/20 | **0.72** (0.66-0.77; 0.48-1.10) 18/20 | same |
| hu Th9h6c | 16bit | 1 | 0.54 | **0.98** (0.97-1.00; 0.95-1.07) 6/8 | **0.75** (0.73-0.76; 0.68-0.83) 8/8 | **0.74** (0.72-0.80; 0.70-0.86) 8/8 | same |
| hu Th9h6c2s | 16bit | 1 | 0.34 | **0.98** (0.85-1.11; 0.67-1.35) 11/20 | **0.70** (0.62-0.73; 0.46-0.87) 20/20 | **0.68** (0.61-0.73; 0.38-1.09) 19/20 | same |
| 3icm Ks8d4c7h | 16bit | 3 | 0.44 | **1.00** (0.96-1.02; 0.93-1.24) 3/10 | **0.47** (0.45-0.49; 0.44-0.51) 10/10 | **0.44** (0.44-0.45; 0.41-0.49) 10/10 | same |
| 3way Ks8d4c7h | 16bit | 3 | 0.28 | **1.02** (0.99-1.25; 0.95-1.59) 5/10 | **0.45** (0.44-0.53; 0.38-0.70) 10/10 | **0.40** (0.39-0.40; 0.33-0.43) 10/10 | same |
| 3way Th9h6c2s | 16bit | 3 | 0.28 | **1.00** (0.99-1.01; 0.91-1.11) 4/10 | **0.45** (0.44-0.47; 0.38-0.54) 10/10 | **0.40** (0.38-0.40; 0.34-0.53) 10/10 | same |
| hu 8d8c3hKs | 16bit | 3 | 0.09 | **1.02** (0.96-1.08; 0.80-1.26) 9/20 | **0.67** (0.61-0.73; 0.51-1.13) 19/20 | **0.68** (0.61-0.75; 0.51-0.98) 20/20 | same |
| hu Kh7d2c | f32 | 3 | 0.38 | **0.96** (0.89-0.99; 0.76-1.07) 6/8 | **0.77** (0.75-0.84; 0.66-1.01) 7/8 | **0.75** (0.72-0.76; 0.58-0.85) 8/8 | same |
| hu Kh7d2c | 16bit | 3 | 0.37 | **1.01** (0.96-1.04; 0.76-1.07) 2/8 | **0.78** (0.76-0.79; 0.61-1.09) 7/8 | **0.74** (0.67-0.75; 0.54-0.99) 8/8 | same |
| hu Kh7d2c5s | f32 | 3 | 0.12 | **1.01** (0.97-1.14; 0.66-1.31) 9/20 | **0.71** (0.68-0.77; 0.49-0.96) 20/20 | **0.70** (0.66-0.73; 0.60-0.91) 20/20 | same |
| hu Kh7d2c5s | 16bit | 3 | 0.12 | **0.95** (0.92-1.01; 0.56-1.10) 15/20 | **0.68** (0.65-0.74; 0.43-0.92) 20/20 | **0.71** (0.66-0.74; 0.53-0.81) 20/20 | same |
| hu Kh7d2c5s | compact | 3 | 0.11 | **0.94** (0.86-1.04; 0.67-1.34) 14/20 | **0.78** (0.70-0.82; 0.55-0.98) 20/20 | **0.76** (0.69-0.83; 0.61-0.98) 20/20 | same |
| hu Qh9h4h2c | 16bit | 3 | 0.09 | **1.01** (0.94-1.10; 0.85-1.26) 9/20 | **0.72** (0.67-0.79; 0.52-1.00) 20/20 | **0.72** (0.68-0.76; 0.59-0.95) 20/20 | same |
| hu Th9h6c | 16bit | 3 | 0.23 | **0.98** (0.97-1.00; 0.84-1.45) 6/8 | **0.77** (0.71-0.96; 0.62-1.20) 7/8 | **0.73** (0.69-0.76; 0.63-0.93) 8/8 | same |
| hu Th9h6c2s | 16bit | 3 | 0.13 | **1.00** (0.93-1.02; 0.71-1.25) 11/20 | **0.68** (0.64-0.73; 0.53-0.93) 20/20 | **0.68** (0.64-0.72; 0.47-0.82) 20/20 | same |

### arm64 Linux (Neoverse N2 and V3), run t6: iterations

| spot | storage | threads | base s | off | four | on | bits |
|---|---|---|---|---|---|---|---|
| 3icm Ks8d4c7h | 16bit | 1 | 0.83 | **0.99** (0.99-0.99; 0.99-0.99) 20/20 | **0.53** (0.52-0.53; 0.52-0.53) 20/20 | **0.52** (0.51-0.52; 0.51-0.54) 20/20 | same |
| 3way Ks8d4c | 16bit | 1 | 3.03 | **0.98** (0.95-0.98; 0.94-0.98) 16/16 | **0.73** (0.73-0.73; 0.71-0.75) 16/16 | **0.74** (0.73-0.74; 0.71-0.77) 16/16 | same |
| 3way Ks8d4c7h | 16bit | 1 | 0.57 | **0.99** (0.98-0.99; 0.98-0.99) 20/20 | **0.50** (0.50-0.51; 0.50-0.51) 20/20 | **0.49** (0.49-0.49; 0.48-0.50) 20/20 | same |
| 3way Th9h6c2s | 16bit | 1 | 0.58 | **0.99** (0.99-0.99; 0.98-0.99) 20/20 | **0.51** (0.51-0.52; 0.51-0.52) 20/20 | **0.50** (0.49-0.50; 0.49-0.51) 20/20 | same |
| hu 8d8c3hKs | 16bit | 1 | 0.73 | **0.82** (0.80-0.83; 0.80-0.84) 20/20 | **0.69** (0.68-0.71; 0.68-0.72) 20/20 | **0.68** (0.67-0.70; 0.67-0.70) 20/20 | same |
| hu Kh7d2c | f32 | 1 | 2.48 | **0.99** (0.98-1.00; 0.94-1.07) 11/16 | **0.93** (0.91-0.94; 0.87-1.01) 15/16 | **0.93** (0.92-0.94; 0.88-0.96) 16/16 | same |
| hu Kh7d2c | 16bit | 1 | 2.94 | **0.84** (0.82-0.85; 0.71-0.86) 16/16 | **0.78** (0.76-0.79; 0.68-0.80) 16/16 | **0.77** (0.76-0.78; 0.65-0.79) 16/16 | same |
| hu Kh7d2c5s | f32 | 1 | 0.72 | **0.99** (0.98-1.00; 0.97-1.01) 14/20 | **0.83** (0.81-0.85; 0.80-0.87) 20/20 | **0.81** (0.79-0.83; 0.78-0.85) 20/20 | same |
| hu Kh7d2c5s | 16bit | 1 | 1.02 | **0.81** (0.80-0.83; 0.80-0.84) 20/20 | **0.69** (0.68-0.71; 0.67-0.72) 20/20 | **0.68** (0.67-0.70; 0.66-0.71) 20/20 | same |
| hu Kh7d2c5s | compact | 1 | 1.04 | **0.98** (0.98-0.99; 0.98-1.00) 20/20 | **0.81** (0.80-0.81; 0.80-0.82) 20/20 | **0.80** (0.80-0.81; 0.80-0.81) 20/20 | same |
| hu Qh9h4h2c | 16bit | 1 | 0.74 | **0.82** (0.80-0.84; 0.80-0.85) 20/20 | **0.68** (0.67-0.71; 0.67-0.72) 20/20 | **0.67** (0.66-0.69; 0.66-0.71) 20/20 | same |
| hu Th9h6c | 16bit | 1 | 1.69 | **0.85** (0.83-0.85; 0.81-0.86) 16/16 | **0.79** (0.77-0.80; 0.76-0.81) 16/16 | **0.78** (0.76-0.79; 0.75-0.80) 16/16 | same |
| hu Th9h6c2s | 16bit | 1 | 1.03 | **0.82** (0.81-0.85; 0.80-0.85) 20/20 | **0.69** (0.68-0.72; 0.67-0.73) 20/20 | **0.68** (0.67-0.70; 0.67-0.71) 20/20 | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.21 | **0.99** (0.99-1.00; 0.97-1.05) 17/20 | **0.54** (0.54-0.55; 0.53-0.57) 20/20 | **0.53** (0.53-0.53; 0.52-0.55) 20/20 | same |
| 3way Ks8d4c | 16bit | 4 | 0.75 | **0.97** (0.97-0.98; 0.96-0.99) 16/16 | **0.73** (0.73-0.74; 0.72-0.75) 16/16 | **0.74** (0.73-0.74; 0.73-0.75) 16/16 | same |
| 3way Ks8d4c7h | 16bit | 4 | 0.14 | **0.99** (0.98-0.99; 0.97-0.99) 20/20 | **0.53** (0.53-0.54; 0.52-0.54) 20/20 | **0.52** (0.51-0.52; 0.51-0.53) 20/20 | same |
| 3way Th9h6c2s | 16bit | 4 | 0.15 | **0.99** (0.98-0.99; 0.94-1.00) 19/20 | **0.54** (0.53-0.54; 0.51-0.56) 20/20 | **0.52** (0.52-0.53; 0.49-0.54) 20/20 | same |
| hu 8d8c3hKs | 16bit | 4 | 0.19 | **0.82** (0.81-0.84; 0.79-0.85) 20/20 | **0.72** (0.69-0.73; 0.67-0.76) 20/20 | **0.70** (0.68-0.71; 0.67-0.72) 20/20 | same |
| hu Kh7d2c | f32 | 4 | 0.70 | **0.97** (0.96-0.99; 0.74-1.02) 13/16 | **0.94** (0.91-0.96; 0.82-1.10) 14/16 | **0.92** (0.90-0.94; 0.72-0.98) 16/16 | same |
| hu Kh7d2c | 16bit | 4 | 0.71 | **0.84** (0.83-0.86; 0.81-0.87) 16/16 | **0.80** (0.77-0.81; 0.76-0.92) 16/16 | **0.80** (0.76-0.80; 0.74-0.83) 16/16 | same |
| hu Kh7d2c5s | f32 | 4 | 0.18 | **1.00** (0.99-1.01; 0.98-1.09) 10/20 | **0.85** (0.82-0.86; 0.81-0.89) 20/20 | **0.83** (0.80-0.85; 0.79-0.98) 20/20 | same |
| hu Kh7d2c5s | 16bit | 4 | 0.27 | **0.82** (0.81-0.84; 0.75-0.85) 20/20 | **0.70** (0.69-0.72; 0.64-0.75) 20/20 | **0.69** (0.68-0.71; 0.63-0.72) 20/20 | same |
| hu Kh7d2c5s | compact | 4 | 0.27 | **0.99** (0.98-0.99; 0.98-1.00) 19/20 | **0.81** (0.80-0.82; 0.79-0.85) 20/20 | **0.81** (0.81-0.82; 0.80-0.84) 20/20 | same |
| hu Qh9h4h2c | 16bit | 4 | 0.19 | **0.82** (0.81-0.84; 0.80-0.86) 20/20 | **0.69** (0.68-0.72; 0.67-0.74) 20/20 | **0.68** (0.67-0.70; 0.66-0.72) 20/20 | same |
| hu Th9h6c | 16bit | 4 | 0.45 | **0.84** (0.82-0.87; 0.81-0.94) 16/16 | **0.78** (0.77-0.81; 0.66-0.83) 16/16 | **0.79** (0.76-0.80; 0.65-0.82) 16/16 | same |
| hu Th9h6c2s | 16bit | 4 | 0.26 | **0.83** (0.81-0.85; 0.79-0.86) 20/20 | **0.70** (0.68-0.73; 0.67-0.74) 20/20 | **0.69** (0.67-0.72; 0.67-0.73) 20/20 | same |

### arm64 Linux, run t6: exploitability checks

| spot | storage | threads | base s | off | four | on | bits |
|---|---|---|---|---|---|---|---|
| 3icm Ks8d4c7h | 16bit | 1 | 1.68 | **1.01** (1.00-1.01; 1.00-1.01) 0/20 | **0.49** (0.49-0.49; 0.48-0.49) 20/20 | **0.48** (0.47-0.48; 0.47-0.48) 20/20 | same |
| 3way Ks8d4c7h | 16bit | 1 | 1.08 | **1.01** (1.00-1.01; 1.00-1.01) 0/20 | **0.45** (0.45-0.45; 0.45-0.46) 20/20 | **0.43** (0.43-0.43; 0.42-0.43) 20/20 | same |
| 3way Th9h6c2s | 16bit | 1 | 1.08 | **1.01** (1.00-1.01; 1.00-1.01) 1/20 | **0.45** (0.45-0.46; 0.45-0.46) 20/20 | **0.43** (0.43-0.43; 0.42-0.44) 20/20 | same |
| hu 8d8c3hKs | 16bit | 1 | 0.18 | **0.98** (0.98-0.98; 0.98-0.99) 20/20 | **0.75** (0.74-0.77; 0.74-0.80) 20/20 | **0.73** (0.72-0.74; 0.72-0.74) 20/20 | same |
| hu Kh7d2c | f32 | 1 | 0.93 | **0.98** (0.98-0.99; 0.97-1.08) 15/16 | **0.85** (0.83-0.87; 0.83-0.88) 16/16 | **0.83** (0.82-0.84; 0.81-0.85) 16/16 | same |
| hu Kh7d2c | 16bit | 1 | 0.94 | **0.98** (0.98-0.99; 0.97-0.99) 16/16 | **0.85** (0.83-0.87; 0.83-0.87) 16/16 | **0.83** (0.81-0.85; 0.81-0.85) 16/16 | same |
| hu Kh7d2c5s | f32 | 1 | 0.24 | **0.98** (0.98-0.99; 0.97-1.00) 20/20 | **0.77** (0.75-0.79; 0.75-0.80) 20/20 | **0.74** (0.73-0.76; 0.73-0.76) 20/20 | same |
| hu Kh7d2c5s | 16bit | 1 | 0.25 | **0.98** (0.98-0.98; 0.96-1.00) 19/20 | **0.76** (0.75-0.78; 0.74-0.78) 20/20 | **0.73** (0.73-0.75; 0.72-0.76) 20/20 | same |
| hu Kh7d2c5s | compact | 1 | 0.25 | **0.98** (0.98-0.99; 0.95-1.00) 19/20 | **0.79** (0.79-0.82; 0.78-0.82) 20/20 | **0.78** (0.77-0.79; 0.75-0.79) 20/20 | same |
| hu Qh9h4h2c | 16bit | 1 | 0.19 | **0.98** (0.98-0.99; 0.98-0.99) 20/20 | **0.75** (0.74-0.77; 0.74-0.77) 20/20 | **0.72** (0.72-0.73; 0.72-0.74) 20/20 | same |
| hu Th9h6c | 16bit | 1 | 0.57 | **0.98** (0.98-0.99; 0.97-1.00) 16/16 | **0.85** (0.83-0.87; 0.83-0.87) 16/16 | **0.83** (0.81-0.84; 0.81-0.85) 16/16 | same |
| hu Th9h6c2s | 16bit | 1 | 0.25 | **0.98** (0.98-0.99; 0.97-1.00) 20/20 | **0.75** (0.74-0.77; 0.74-0.78) 20/20 | **0.73** (0.72-0.74; 0.72-0.75) 20/20 | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.42 | **1.01** (1.00-1.01; 1.00-1.02) 0/20 | **0.50** (0.49-0.50; 0.49-0.54) 20/20 | **0.48** (0.48-0.49; 0.48-0.49) 20/20 | same |
| 3way Ks8d4c7h | 16bit | 4 | 0.27 | **1.01** (1.00-1.01; 1.00-1.01) 2/20 | **0.46** (0.46-0.46; 0.46-0.47) 20/20 | **0.44** (0.44-0.44; 0.43-0.47) 20/20 | same |
| 3way Th9h6c2s | 16bit | 4 | 0.27 | **1.01** (1.01-1.01; 1.00-1.01) 0/20 | **0.46** (0.46-0.47; 0.46-0.47) 20/20 | **0.44** (0.44-0.44; 0.43-0.45) 20/20 | same |
| hu 8d8c3hKs | 16bit | 4 | 0.05 | **0.98** (0.98-0.99; 0.96-1.02) 18/20 | **0.76** (0.75-0.78; 0.73-0.81) 20/20 | **0.74** (0.73-0.75; 0.71-0.79) 20/20 | same |
| hu Kh7d2c | f32 | 4 | 0.23 | **0.98** (0.98-0.99; 0.97-1.01) 15/16 | **0.86** (0.84-0.87; 0.83-0.88) 16/16 | **0.83** (0.82-0.84; 0.82-0.85) 16/16 | same |
| hu Kh7d2c | 16bit | 4 | 0.24 | **0.98** (0.98-0.99; 0.97-1.00) 16/16 | **0.85** (0.83-0.87; 0.82-0.88) 16/16 | **0.82** (0.81-0.85; 0.80-0.86) 16/16 | same |
| hu Kh7d2c5s | f32 | 4 | 0.06 | **0.98** (0.98-0.99; 0.93-1.03) 17/20 | **0.78** (0.76-0.80; 0.72-0.89) 20/20 | **0.76** (0.74-0.77; 0.72-0.81) 20/20 | same |
| hu Kh7d2c5s | 16bit | 4 | 0.07 | **0.98** (0.98-0.99; 0.94-1.03) 17/20 | **0.76** (0.75-0.79; 0.73-0.80) 20/20 | **0.74** (0.74-0.75; 0.72-0.77) 20/20 | same |
| hu Kh7d2c5s | compact | 4 | 0.06 | **0.99** (0.98-0.99; 0.97-1.00) 18/20 | **0.81** (0.80-0.82; 0.79-0.83) 20/20 | **0.79** (0.78-0.80; 0.77-1.07) 19/20 | same |
| hu Qh9h4h2c | 16bit | 4 | 0.05 | **0.98** (0.98-0.99; 0.92-1.00) 19/20 | **0.75** (0.74-0.78; 0.69-0.78) 20/20 | **0.73** (0.72-0.75; 0.67-0.77) 20/20 | same |
| hu Th9h6c | 16bit | 4 | 0.15 | **0.98** (0.98-0.99; 0.95-1.02) 14/16 | **0.85** (0.83-0.87; 0.72-0.88) 16/16 | **0.83** (0.81-0.85; 0.70-0.87) 16/16 | same |
| hu Th9h6c2s | 16bit | 4 | 0.07 | **0.98** (0.97-0.98; 0.96-1.00) 20/20 | **0.75** (0.74-0.77; 0.74-0.78) 20/20 | **0.73** (0.72-0.74; 0.72-0.76) 20/20 | same |

### x86-64-v3: the branch this one is built on (67bbcbfaa) against now, phases on

A shared 4-vCPU cloud VM (Xeon). `base` here is 67bbcbfaa, `again` a copy of it (the noise). Iterations, then checks:

| spot | storage | threads | base s | again | on | bits |
|---|---|---|---|---|---|---|
| 3way Ks8d4c | 16bit | 1 | 3.30 | **1.04** (0.91-1.09; 0.70-1.27) 2/6 | **1.05** (0.92-1.25; 0.72-1.26) 2/5 | same |
| 3way Th9h6c2s | 16bit | 1 | 0.34 | **1.03** (0.90-1.30; 0.84-1.48) 3/9 | **0.87** (0.77-1.01; 0.76-1.32) 6/9 | same |
| hu Kh7d2c5s | 16bit | 1 | 0.35 | **1.01** (0.97-1.05; 0.92-1.37) 3/9 | **0.98** (0.95-1.01; 0.89-1.15) 6/9 | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.37 | **0.94** (0.90-0.99; 0.79-1.26) 8/11 | **0.83** (0.81-1.01; 0.76-1.21) 8/11 | same |
| 3way Ks8d4c | 16bit | 4 | 2.40 | **0.99** (0.91-1.03; 0.87-1.06) 5/9 | **0.91** (0.89-0.99; 0.86-1.05) 8/9 | same |
| 3way Ks8d4c7h | 16bit | 4 | 0.29 | **1.07** (0.95-1.10; 0.86-1.46) 4/11 | **0.96** (0.93-1.04; 0.83-1.29) 7/11 | same |
| hu Kh7d2c5s | f32 | 4 | 0.19 | **0.96** (0.90-0.99; 0.82-1.04) 9/11 | **0.91** (0.87-0.98; 0.82-1.06) 9/11 | same |
| hu Kh7d2c5s | 16bit | 4 | 0.19 | **0.99** (0.94-1.02; 0.75-1.12) 6/11 | **0.98** (0.89-1.04; 0.83-1.28) 7/11 | same |
| hu Th9h6c2s | compact | 4 | 0.20 | **0.97** (0.95-1.00; 0.89-1.19) 8/11 | **0.96** (0.92-1.00; 0.79-1.12) 8/11 | same |

| spot | storage | threads | base s | again | on | bits |
|---|---|---|---|---|---|---|
| 3way Th9h6c2s | 16bit | 1 | 0.55 | **1.04** (1.01-1.22; 0.88-1.35) 2/9 | **0.90** (0.86-1.01; 0.74-1.05) 6/9 | same |
| hu Kh7d2c5s | 16bit | 1 | 0.16 | **1.08** (0.99-1.41; 0.99-1.57) 3/9 | **0.98** (0.95-1.00; 0.87-1.01) 6/9 | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.26 | **0.99** (0.89-1.04; 0.80-1.42) 7/11 | **0.82** (0.76-0.85; 0.69-1.11) 10/11 | same |
| 3way Ks8d4c7h | 16bit | 4 | 0.30 | **1.07** (0.94-1.11; 0.83-1.16) 4/11 | **0.95** (0.89-0.98; 0.77-1.08) 9/11 | same |
| hu Kh7d2c5s | f32 | 4 | 0.06 | **0.95** (0.92-0.98; 0.72-1.11) 9/11 | **0.94** (0.91-0.98; 0.77-1.10) 9/11 | same |
| hu Kh7d2c5s | 16bit | 4 | 0.06 | **1.09** (0.99-1.11; 0.87-1.12) 4/11 | **0.98** (0.97-1.01; 0.84-1.06) 7/11 | same |
| hu Th9h6c2s | compact | 4 | 0.07 | **0.91** (0.88-1.06; 0.81-1.36) 6/11 | **0.99** (0.87-1.10; 0.80-1.35) 6/11 | same |

The noise is as large as most of these differences; the instructions (callgrind, one thread) are clearer: 2-way Kh7d2c5s 16-bit 1.621 -> 1.616 G, 3-way Th9h6c2s 3.297 -> 2.911 G (0.88),
3-way ICM Ks8d4c7h 5.416 -> 4.346 G (0.80).

## M3 Pro

**Done on 2026-12-24** (901ad62bf against 2359bb3fa; raw files `30_cpu_speed_*` in `results/mac_checks_2026-12-23` on `theta-mac-checks-1224`, copied to `raw/m3pro_*`; recomputed for `REVIEW.md`): it meets the rule below. Time with the phases on / time of the base,
lowest and highest median over the spots, 7 rounds, every fingerprint the same, faster in all 546 comparisons:

| spots | iterations, 11 threads | 5 threads | 1 thread | checks, 11 threads | 5 threads | 1 thread |
|---|---|---|---|---|---|---|
| 2-way turns (6) | 0.68-0.78 | 0.67-0.74 | 0.65-0.73 | 0.70-0.76 | 0.65-0.73 | 0.62-0.70 |
| 2-way flops (3) | 0.72-0.83 | 0.74-0.82 | 0.76-0.87 | 0.75-0.76 | 0.72-0.73 | 0.73 |
| 3-way turns, chip EV (2) | 0.54 | 0.51 | 0.48-0.49 | 0.40 | 0.39-0.40 | 0.39 |
| 3-way turn, ICM (1) | 0.60 | 0.58 | 0.53 | 0.45 | 0.45 | 0.45 |
| 3-way flop (1) | 0.79 | 0.79 | 0.73 | 0.53 | 0.53 | 0.58 |

**Turned on for Apple silicon on 2026-12-24** (branch `theta-cpu-speed-arm64-on`), the owner's decision after this run: "make this default on". A tuning file measured with the old walk goes stale by itself
(`cpu_walk` in its fingerprint). The memory estimate does not know the walk: 3-way solves hold about 3 MB more per thread with the phases (measured on arm64 Linux, `REVIEW.md`).
Tests on that M3 Pro with the new default (`--profile fast-test`): theta-postflop 283 passed, 7 ignored; theta-api `golden_api` 6 of 6, no golden moved; theta-cli `tune` 4 of 4.

Phases off against the base: iterations 0.84-1.00, checks 0.97-1.03. One stack depth per kind of spot, but for the ICM spot's uneven stacks. The commands, `node` only, from `theta/` (each of the first two runs took at most about 20 minutes on the 3-core M1 runner):

    git worktree add --detach ../../code-wt-cpu-base 2359bb3fa
    cp crates/theta-postflop/examples/cpu_speed.rs ../../code-wt-cpu-base/theta/crates/theta-postflop/examples/
    (cd ../../code-wt-cpu-base/theta && CARGO_TARGET_DIR=target-cpu cargo build --release -p theta-postflop --example cpu_speed)
    CARGO_TARGET_DIR=target-cpu cargo build --release -p theta-postflop --example cpu_speed
    B=../../code-wt-cpu-base/theta/target-cpu/release/examples/cpu_speed; N=target-cpu/release/examples/cpu_speed; D=results/cpu_speed_arm64_2026-12-24
    LONG=(hu:Kh7d2c5s:f32:200:40 hu:Kh7d2c5s:16bit:200:40 hu:Th9h6c2s:16bit:200:40 hu:Qh9h4h2c:16bit:200:40 hu:8d8c3hKs:16bit:200:40 hu:Kh7d2c5s:compact:150:40
        hu:Kh7d2c:f32:20:5 hu:Kh7d2c:16bit:20:5 hu:Th9h6c:16bit:20:5 3way:Ks8d4c7h:16bit:10:5 3way:Th9h6c2s:16bit:10:5 3icm:Ks8d4c7h:16bit:10:5 3way:Ks8d4c:16bit:4:2)
    SHORT=(hu:Kh7d2c5s:f32:50:10 hu:Kh7d2c5s:16bit:50:10 hu:Th9h6c2s:16bit:50:10 hu:Qh9h4h2c:16bit:50:10 hu:8d8c3hKs:16bit:50:10 hu:Kh7d2c5s:compact:50:10
        hu:Kh7d2c:f32:5:1 hu:Kh7d2c:16bit:5:1 hu:Th9h6c:16bit:5:1 3way:Ks8d4c7h:16bit:3:1 3way:Th9h6c2s:16bit:3:1 3icm:Ks8d4c7h:16bit:3:1 3way:Ks8d4c:16bit:1:1)
    BUILDS=(base=$B off=THETA_RIVER_PHASES=0@$N on=THETA_RIVER_PHASES=1@$N)
    # by day: BENCH_ANYTIME=1 in front
    scripts/bench.sh lock --quiet -- node $D/ab.mjs 7 11 $D/raw/m3pro_11.jsonl $BUILDS -- $LONG       # every core, efficiency cores included
    scripts/bench.sh lock --quiet -- node $D/ab.mjs 7 5 $D/raw/m3pro_5.jsonl $BUILDS -- $LONG
    scripts/bench.sh lock --quiet -- node $D/ab.mjs 7 1 $D/raw/m3pro_1.jsonl $BUILDS -- $SHORT

(zsh; in bash write `"${BUILDS[@]}"`, `"${LONG[@]}"` and `"${SHORT[@]}"`.)

**Rule** (met). Every row must say `same`. If no `on` median, iterations or checks, is above 1.00: set `kernel::PHASES_DEFAULT` to `true`, drop the `apple` exception in `tests/river_phases.rs`, and
change the sentence on Apple silicon in `crates/theta-postflop/README.md`, `docs/PLATFORMS.md` and `docs/reference/multiway.md`. If only 2-way or only 3-way loses, keep that one off:
the conditions are `fast::river_in_phases` and `multiway::river::in_phases`. `off` against the base answers what is owed from the first stage: the small changes that stay on without
the phases (on the M1 runner 0.84-1.04).

## Reproduce

`arm-speed.yml` is the workflow of run t6. It ran on temporary branches `arm-speed/*` of the public mirror, each one commit on its main (61deea219, the same tree as 2359bb3fa): the
engine crate, `ab.mjs` and the workflow.

    node ab.mjs ROUNDS THREADS OUT.jsonl base=PATH on=THETA_RIVER_PHASES=1@PATH -- hu:Kh7d2c5s:16bit:40:15 ...
    node tables.mjs [--checks] raw/t6_m1_*.jsonl

| raw files | what | engine |
|---|---|---|
| `t1_*` | the first timings: `base`, `again` (its copy), `off`, `on` | 67bbcbfaa |
| `t2_*` | `v0` = 67bbcbfaa, `v1` = change 4 added, `l8` = eight lanes everywhere | |
| `t5_*` | `on` = changes 1, 2, 4, 5, `l8` = the same with eight lanes everywhere | |
| `t6_*` | the final engine; `four` = t5's `on` | dc77882fc |
| `x86_v3_tip_vs_new` | `base` = 67bbcbfaa, `on` = final (`RUSTFLAGS="-C target-cpu=x86-64-v3"`) | dc77882fc |

Runs t3 and t4 were cancelled (superseded, or no macOS runner within 15 minutes) and are not used. In run t6 two macOS jobs (flops and 3-way turns, part 1 of 2) never got a runner,
so on the M1 those rows come from one machine and 8 to 10 rounds. The bits run on arm64 Linux was a run of its own (t7, no raw file: 4 jobs of 200 seeds).

## Merge notes

- Touches `multiway/lanes.rs`, `multiway/river.rs`, `lanes.rs`, `river.rs`, `simd.rs`; not `multiway/solver.rs`. It contains `theta-cpu-speed-1223` and merges after it.
- **With `theta-cpu-micro`** (trial merge of 6cdb18891, after its last review commits): one conflict, `docs/PLATFORMS.md`. Keep this branch's sentence on arm64 ("on by default, Apple silicon included"), drop
  the other side's "Off by default on arm64", and keep its new item "Lanes in AVX registers" after it. `examples/cpu_speed.rs` merges by itself (its `first_s`, this branch's `BOARD@X`).
  `src/simd.rs` and `multiway/river.rs` merge by themselves, and rightly: its AVX form takes `K == 4` only, x86-64 never runs eight lanes, and arm64 has no AVX, so eight lanes always use
  the plain arrays. Its gains for the ICM kernels were measured on the old kernels: time 3-way and ICM on x86 again with both. Its huge pages also apply to arm64 Linux.
  After any merge of the two run `phase_grid` against the base (`REVIEW.md`); the bits must stay.
- The CPU / GPU crossovers of `auto` move further on x86 and arm64 for 3-way; not changed here.
- Independent review: `REVIEW.md`.
