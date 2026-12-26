# CPU postflop speed: several terminals per sweep, faster 16-bit rows (2026-12-23, branch theta-cpu-speed-1223)

Base: 2359bb3fa (theta-zero-reach-cubecl-fix). **Every answer keeps the same bits**: no golden, setting, default, stopping
point or iteration count changes, and no new `unsafe`.

**Result** (x86-64-v3 build, 4 threads, medians of paired runs; time of the new build / time of the base):

| solve | iterations | exploitability check |
|---|---|---|
| heads-up turn, f32 (4 textures) | 0.75-0.79 | 0.61-0.71 |
| heads-up turn, 16-bit (4 textures) | 0.59-0.62 | 0.64-0.66 |
| heads-up turn, compact / low memory | 0.67 / 0.72 | 0.68 / 0.66 |
| heads-up flop, 16-bit (4 textures) / f32 (1) | 0.74-0.77 / 0.87 | 0.70-0.85 / 0.78 |
| 3-way turn, chip EV (4 textures, 16-bit) and ICM (2) | 0.58-0.60, 0.61-0.63 | 0.45-0.48, 0.48-0.49 |
| 3-way flop (2, no all-ins in the menu) | 0.76-0.81 | 0.50-0.51 |

A whole solve to 0.3 % of the pot (`pf_perf`, a check every 10 iterations): turn_srp f32 0.671 -> 0.477 s (0.72), 16-bit
0.983 -> 0.583 s (0.59), 7 pairs each; flop_small 16-bit 57.5 -> 37.2 s (0.65, one pair).

**Not measured: Apple silicon** (last section). NEON holds two f64 per register against AVX2's four, and an earlier form of
the main idea lost on an M3, so **the phases are off by default on arm64** (`kernel::PHASES_DEFAULT`) until the Mac has timed
them; `THETA_RIVER_PHASES=1` turns them on. Independent review, its fixes and its own timings: [`REVIEW.md`](REVIEW.md).

## Where the time went (base)

Callgrind, one thread, `pf_perf` turn_srp, 20 iterations and a check, x86-64-v3 (`perf` is not available on the machine):

| function | f32 | 16-bit |
|---|---|---|
| `showdown_into` (the showdown sweep) | 71 % | 57 % |
| `fold_into` | 12 % | 9 % |
| `walk` (reach, regret and sum updates) | 7 % | 6 % |
| `regret_match_into` | 5 % | 4 % |
| `Packed::store_strat` + `store_regrets` (16-bit encode) | - | 17 % |
| everything else (allocation, dealing, chance sums, the check's averages) | 5 % | 7 % |

3-way (`multiway_profile river_srp3`, 20 iterations): the terminal kernels are 85 % of the instructions and 97 % of an
iteration's time. Building the tree takes 2-20 ms on these turns. Flops are the same mix with more waiting for memory (instruction
counts understate the regret and sum rows there), which is why they gain less than turns.

A showdown sweep is one serial chain of f64 additions whose order fixes the answer's bits, so one sweep cannot use a vector
register. But a river subtree has one showdown table: its showdowns differ only in the opponent's reach and the payoff.

## What changed

1. **Terminals in lanes** (`src/lanes.rs`, `src/multiway/lanes.rs`). Four terminals of one board in one sweep, one per
   SIMD lane. Each lane does the single kernel's operations in its order. Kernels: the heads-up showdown and fold;
   3-way `two_way`, `sweep_u`, and for ICM `semi` and `folded_showdown`. In the microbenchmark (`terminal_speed`) eight heads-up
   showdowns take 13.8 us in lanes against 47.7 us one by one (3.4x).
2. **River subtrees in phases** (`src/river.rs`, `src/multiway/river.rs`), so that there are terminals to batch: strategies
   and reaches on the way down, the subtree's terminals, then values and updates on the way up. Used by DCFR, by the variants
   without predictions or pruning (compact, low memory), and by the exploitability walks. Bunching weights, 4 players, and
   subtrees the opponent does not reach go node by node as before.
3. **3-way turns in phases**: the all-in runouts of a turn's lines are valued together, river card by river card, because
   alone each has a table to itself. Turn iterations 0.91-0.92 and checks 0.88-0.91 of the time before this step (11
   pairs, 3 spots); neutral on a flop without all-ins (1.01, 14 pairs).
4. **ICM payoff weights** in `Route`, worked out once per game instead of at every terminal.
5. **16-bit rows in vector loops** (`tree::whole`, `tree::dithers`). Rust's saturating casts from f32 to 16 bits compile to one
   conversion per entry. The encoder now clamps, adds 1.5 x 2^23 and reads the code from the float's low bits, and takes the
   dither's hash as a running sum instead of two 64-bit products per entry (arm64 keeps the casts: NEON has them for vectors). Nearest rounding 0.99 -> 0.32 ns per entry, stochastic
   1.84 -> 0.39 ns; heads-up 16-bit turn iterations 0.74 of the time before this step.
6. `no_reach` stops at the first block with a reach instead of folding the whole row.

## Tried and dropped

| idea | measured | verdict |
|---|---|---|
| Eight lanes instead of four | iterations 0.98 (heads-up turn), 1.02 (3-way), 1.03 (ICM) | no gain on AVX2 |
| Heads-up turns in phases, all-in runouts batched as in 3-way | turn iterations 1.06 (16-bit), 1.20 (f32), 1.07 (compact) on 4 threads, flops 0.99-1.02 | slower: a heads-up runout sweep is cheap, and the turn's lines no longer start in parallel |
| Row scale (`f32::max` fold) as an integer maximum | 0.18 -> 0.49 ns per entry | slower: the compiler already vectorises the float fold |
| Casts through i32 after the clamp | nearest 0.99 -> 1.41 ns, stochastic 1.84 -> 2.12 ns per entry | slower: that saturating cast is not vectorised either; replaced by item 5 |
| Fewer exploitability checks | not tried | results/check_timing_2026-12-22 has it (`check_timing`); here each check got cheaper |

**An earlier verdict revised.** results/pf_perf_2026-12-15 tried item 2 heads-up on an M3 and dropped it (K72r +15 % CPU). It gained
1.67x per showdown, because every lane read its own reach row, and ran before the arena storage. The kernels here read the reaches
transposed (one load per hand) and gain 3.4x on AVX2. Whether that is enough on an M3 is open.

## How it is checked

- `river::tests` and `multiway::river::tests`: each lane against its own single call, bit for bit, on random rivers, ranges,
  reaches (zeros, a lane without reach) and payoffs; the phases against the node-by-node walk, iteration by iteration:
  node values, every stored regret and sum, best-response and average values. Cases: both storages, DCFR and DCFR+, rake, ICM, a
  locked line (unreached subtrees), a board that plays, a 3-way turn with runouts, batches on one thread and across threads.
  Faults planted in both walks fail them.
- `tree::row_fill_tests`: the row encoders against the plain expressions, with NaN, infinities, subnormals and overflowing scales.
- Suites: theta-postflop all pass (186 library tests and the integration tests); theta-api `golden_api`, `multiway_*`,
  `postflop_*` (bunching, calc_locks, locks, solver), `study_postflop`, `audit_postflop` all pass, no golden re-recorded.
  `api_golden_0` first failed because the machine had no `sqlite3` program; with it installed it passes.
- `scripts/check-arch.sh --strict`: 0 violations. Clippy on theta-postflop: no warning in the new code, 117 against 121 before.
  `--features gpu-cubecl` and `checked-kernels` build.
- arm64 (cross-compiled, run under qemu): the base and the new build give the same fingerprints as x86 on six spots, and
  the kernels use NEON's two-lane instructions. Emulation says nothing about speed.
- Not run: Miri and Kani (no nightly toolchain here; no `unsafe` was added or changed), Metal, `scripts/check-docs.sh` (needs a
  release build of `theta`; no operation or command changed).

## Measurements

**Machine:** a shared cloud VM, 4 vCPU of an Intel Xeon (Sapphire Rapids, 2.1 GHz), 15 GB, Linux 6.18, rustc 1.97.0. The same binary
varies by up to 2x between runs, so base and new alternate, a fresh process each, and the ratio is the median of the
pairs (lowest-highest in brackets). Nothing else ran during timings.

**Spots** (`examples/cpu_speed.rs`). **Ante structure:** heads-up none (the pot is dead money at the root): BB against a BTN open,
pot 1000, 2000 behind on turns and rivers (bets 33 / 75 % and all-in), 3500 on flops (bet 75 % and all-in), raises all-in only, cap 2,
suit-isomorphic. 3-way: BB, CO, BTN, pot 9 bb (3 x 2.5 bb, SB 0.5 dead, BB ante 1 bb on top of the stack), 97.5 bb behind; turns and rivers
bet 50 % and all-in, cap 2; flops bet 50 %, cap 1, narrow ranges, no all-in. `3icm`: the same pot, 21 / 16 / 31 bb behind, six left
(others 20 / 15 / 50), payouts 40 / 25 / 15 / 10 / 6 / 4 (Malmuth-Harville). Storage `li` = low memory (DCFR+, last iterate).
`bits` compares a fingerprint of the stored regrets and sums (f32 rows), every hand's EV and the check's numbers, over all runs.

### Heads-up turns and rivers (x86-64-v3, 7 pairs)

| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |
|---|---|---|---|---|---|---|---|
| hu Kh7d2c5s | f32 | 4 | 0.266 -> 0.206 | **0.79** (0.68-0.90) | 0.079 -> 0.049 | **0.68** (0.54-0.84) | same |
| hu Kh7d2c5s | 16bit | 4 | 0.334 -> 0.210 | **0.62** (0.57-0.65) | 0.077 -> 0.049 | **0.65** (0.55-0.73) | same |
| hu Th9h6c2s | f32 | 4 | 0.275 -> 0.206 | **0.76** (0.60-0.96) | 0.078 -> 0.052 | **0.66** (0.48-0.89) | same |
| hu Th9h6c2s | 16bit | 4 | 0.389 -> 0.240 | **0.62** (0.57-0.75) | 0.089 -> 0.054 | **0.66** (0.55-0.75) | same |
| hu Qh9h4h2c | f32 | 4 | 0.207 -> 0.176 | **0.79** (0.70-0.92) | 0.061 -> 0.047 | **0.71** (0.58-0.97) | same |
| hu Qh9h4h2c | 16bit | 4 | 0.260 -> 0.180 | **0.62** (0.54-0.71) | 0.066 -> 0.042 | **0.64** (0.53-0.76) | same |
| hu 8d8c3hKs | f32 | 4 | 0.191 -> 0.149 | **0.75** (0.55-0.96) | 0.060 -> 0.037 | **0.61** (0.45-0.72) | same |
| hu 8d8c3hKs | 16bit | 4 | 0.284 -> 0.168 | **0.59** (0.57-0.67) | 0.063 -> 0.036 | **0.64** (0.57-0.74) | same |
| hu Kh7d2c5s | compact | 4 | 0.223 -> 0.156 | **0.67** (0.63-0.74) | 0.074 -> 0.050 | **0.68** (0.56-0.75) | same |
| hu Th9h6c2s | li | 4 | 0.258 -> 0.187 | **0.72** (0.63-0.75) | 0.075 -> 0.052 | **0.66** (0.54-0.79) | same |
| hu Kh7d2c5s9h | 16bit | 4 | 0.085 -> 0.043 | **0.61** (0.42-0.75) | 0.023 -> 0.013 | **0.59** (0.33-0.80) | same |
| hu 8d8c3hKs3s | f32 | 4 | 0.054 -> 0.042 | **0.76** (0.60-1.01) | 0.020 -> 0.020 | **0.91** (0.54-1.00) | same |

### Heads-up flops (x86-64-v3, 5 pairs)

| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |
|---|---|---|---|---|---|---|---|
| hu Kh7d2c | f32 | 4 | 2.515 -> 2.374 | **0.87** (0.82-1.01) | 0.561 -> 0.449 | **0.78** (0.58-0.95) | same |
| hu Kh7d2c | 16bit | 4 | 2.316 -> 1.739 | **0.75** (0.73-0.79) | 0.604 -> 0.413 | **0.70** (0.59-0.93) | same |
| hu Th9h6c | 16bit | 4 | 1.463 -> 1.093 | **0.74** (0.60-0.81) | 0.350 -> 0.251 | **0.71** (0.59-0.93) | same |
| hu Qh9h4h | 16bit | 4 | 1.164 -> 0.893 | **0.77** (0.74-0.81) | 0.235 -> 0.179 | **0.78** (0.67-0.95) | same |
| hu 8d8c3h | 16bit | 4 | 1.471 -> 1.119 | **0.76** (0.72-0.90) | 0.328 -> 0.283 | **0.85** (0.68-1.02) | same |

### 3-way turns and rivers (x86-64-v3, 7 pairs)

| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |
|---|---|---|---|---|---|---|---|
| 3way Ks8d4c7h | 16bit | 4 | 0.462 -> 0.276 | **0.59** (0.53-0.66) | 0.607 -> 0.272 | **0.46** (0.43-0.52) | same |
| 3way Ks8d4c7h | f32 | 4 | 0.521 -> 0.343 | **0.65** (0.57-0.74) | 0.620 -> 0.288 | **0.46** (0.41-0.55) | same |
| 3way Th9h6c2s | 16bit | 4 | 0.474 -> 0.286 | **0.58** (0.56-0.65) | 0.579 -> 0.280 | **0.48** (0.44-0.51) | same |
| 3way Qh9h4h2c | 16bit | 4 | 0.523 -> 0.318 | **0.60** (0.55-0.63) | 0.607 -> 0.281 | **0.47** (0.44-0.50) | same |
| 3way 8d8c3hKs | 16bit | 4 | 0.509 -> 0.306 | **0.58** (0.49-0.72) | 0.617 -> 0.293 | **0.45** (0.40-0.49) | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.741 -> 0.435 | **0.61** (0.56-0.68) | 1.003 -> 0.486 | **0.48** (0.45-0.52) | same |
| 3icm Th9h6c2s | 16bit | 4 | 0.646 -> 0.403 | **0.63** (0.62-0.65) | 0.954 -> 0.468 | **0.49** (0.48-0.52) | same |
| 3way Ks8d4c7h2s | 16bit | 4 | 0.045 -> 0.037 | **0.80** (0.76-0.88) | 0.034 -> 0.021 | **0.63** (0.56-0.67) | same |
| 3icm Ks8d4c7h2s | 16bit | 4 | 0.062 -> 0.051 | **0.81** (0.79-0.83) | 0.054 -> 0.031 | **0.58** (0.56-0.60) | same |

### 3-way flops (x86-64-v3, 5 pairs)

| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |
|---|---|---|---|---|---|---|---|
| 3way Ks8d4c | 16bit | 4 | 2.670 -> 1.983 | **0.76** (0.62-0.79) | 2.324 -> 1.194 | **0.51** (0.49-0.54) | same |
| 3way 8d8s4c | 16bit | 4 | 2.716 -> 2.155 | **0.81** (0.75-0.83) | 2.413 -> 1.320 | **0.50** (0.48-0.62) | same |

### The tuned build (`target-cpu=native` without gathers, as `scripts/setup.sh` makes; AVX-512 processor, 5 pairs)

| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |
|---|---|---|---|---|---|---|---|
| hu Kh7d2c5s | f32 | 4 | 0.237 -> 0.181 | **0.76** (0.72-0.80) | 0.068 -> 0.048 | **0.72** (0.61-0.80) | same |
| hu Kh7d2c5s | 16bit | 4 | 0.359 -> 0.221 | **0.61** (0.54-0.66) | 0.076 -> 0.047 | **0.62** (0.58-0.67) | same |
| 3way Ks8d4c7h | 16bit | 4 | 0.475 -> 0.274 | **0.57** (0.50-0.59) | 0.653 -> 0.288 | **0.44** (0.41-0.45) | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.751 -> 0.396 | **0.53** (0.45-0.60) | 1.037 -> 0.466 | **0.46** (0.43-0.48) | same |

### The portable build (SSE2, 5 pairs)

| spot | storage | threads | iterations: base -> new s | ratio (range) | checks: base -> new s | ratio (range) | bits |
|---|---|---|---|---|---|---|---|
| hu Kh7d2c5s | f32 | 4 | 0.260 -> 0.222 | **0.84** (0.68-0.90) | 0.079 -> 0.063 | **0.80** (0.74-0.89) | same |
| hu Kh7d2c5s | 16bit | 4 | 0.510 -> 0.396 | **0.76** (0.72-0.78) | 0.081 -> 0.062 | **0.77** (0.73-0.82) | same |
| 3way Ks8d4c7h | 16bit | 4 | 0.485 -> 0.353 | **0.73** (0.61-0.90) | 0.577 -> 0.343 | **0.60** (0.51-0.63) | same |
| 3icm Ks8d4c7h | 16bit | 4 | 0.725 -> 0.485 | **0.67** (0.59-0.72) | 0.952 -> 0.534 | **0.57** (0.54-0.62) | same |

### Instructions (callgrind, one thread, tree build and fingerprint included)

| solve | base | new | ratio |
|---|---|---|---|
| hu Kh7d2c5s f32, 10 iterations | 2.206 G | 1.470 G | 0.67 |
| hu Kh7d2c5s 16-bit, 10 iterations | 2.427 G | 1.412 G | 0.58 |
| 3way Ks8d4c7h 16-bit, 1 iteration | 7.799 G | 3.235 G | 0.41 |
| 3icm Ks8d4c7h 16-bit, 1 iteration | 11.441 G | 5.414 G | 0.47 |

### Peak resident memory (MB, 4 threads, median of 3)

| solve | base | new |
|---|---|---|
| hu Kh7d2c5s9h 16-bit | 13 | 13 |
| hu Kh7d2c5s 16-bit | 16 | 17 |
| hu Kh7d2c 16-bit | 518 | 518 |
| 3way Ks8d4c7h 16-bit | 31 | 38 |
| 3icm Ks8d4c7h 16-bit | 34 | 44 |
| 3way Ks8d4c 16-bit | 492 | 494 |

The memory estimates were not changed: about 2 MB more per thread in 3-way solves. For a large river menu the scratch grew with
the tree until the review bounded it (256 action rows per subtree, `kernel::PHASE_ROWS`; REVIEW.md).

## Commands

    # both builds; copy examples/cpu_speed.rs into a checkout of the base (git worktree add --detach DIR 2359bb3fa) first
    RUSTFLAGS="-C target-cpu=x86-64-v3" CARGO_TARGET_DIR=T cargo build --release -p theta-postflop --example cpu_speed --example pf_perf
    #   portable: -C target-cpu=x86-64; tuned: -C target-cpu=native -C target-feature=+prefer-no-gather,+prefer-no-scatter
    python3 results/cpu_speed_2026-12-23/ab.py BASE/cpu_speed NEW/cpu_speed 7 4 out.jsonl \
        hu:Kh7d2c5s:16bit:40:15 3way:Ks8d4c7h:16bit:3:2      # kind:board:storage:iterations:checks
    RAYON_NUM_THREADS=1 valgrind --tool=callgrind NEW/cpu_speed hu Kh7d2c5s 16bit 10 0
    PF_PERF_COMPRESS=1 NEW/pf_perf turn_srp                  # to 0.3 % of the pot
    cargo test --release -p theta-postflop --lib terminal_speed -- --ignored --nocapture

`raw/*.jsonl` holds every run of the tables above.

## Merge notes

- `theta-3way-nodelocks` changes the 3-way best response at a locked hand in `values_both`. That arithmetic is now in
  `multiway::solver::both_own`, which every street uses. The merge will conflict there: the lock rule goes into `both_own` (its
  first argument is the decision, unused until then). That branch's test
  `the_best_response_keeps_nodelocked_hands_on_their_rows` fails if it is missed.
- `auto` picks the GPU where it measured faster than the old CPU code (`gpu_multiway_route`, `flop_device`). Those crossover
  points are now too low on x86. Not changed here.
- The 3-way time estimate (`UNIT_SECONDS`, fitted on an M3 Pro) reads high on x86 for the same reason.

## Owed on the Mac

**Done on 2026-12-24, and the phases are on by default on arm64 since then:** [`../cpu_speed_arm64_2026-12-24`](../cpu_speed_arm64_2026-12-24/README.md). What follows is as it was before.

The Mac runs the old walk until this is done (`kernel::PHASES_DEFAULT`). One new build holds both walks; `ab.py` takes
`VARIABLE=VALUE PATH` as a build. Plain release builds (no `RUSTFLAGS`); by day set `BENCH_ANYTIME=1` (scripts/bench.sh). The
base checkout needs `examples/cpu_speed.rs` copied in. From `theta/`:

    git worktree add --detach ../../code-wt-cpu-base 2359bb3fa
    cp crates/theta-postflop/examples/cpu_speed.rs ../../code-wt-cpu-base/theta/crates/theta-postflop/examples/
    (cd ../../code-wt-cpu-base/theta && CARGO_TARGET_DIR=target-cpu cargo build --release -p theta-postflop --example cpu_speed)
    CARGO_TARGET_DIR=target-cpu cargo build --release -p theta-postflop --example cpu_speed
    B=../../code-wt-cpu-base/theta/target-cpu/release/examples/cpu_speed; N=target-cpu/release/examples/cpu_speed
    SPOTS="hu:Kh7d2c5s:f32:200:40 hu:Kh7d2c5s:16bit:200:40 hu:Th9h6c2s:16bit:200:40 hu:Qh9h4h2c:16bit:200:40 hu:8d8c3hKs:16bit:200:40 \
        hu:Kh7d2c5s:compact:150:40 hu:Kh7d2c:f32:20:5 hu:Kh7d2c:16bit:20:5 hu:Th9h6c:16bit:20:5 \
        3way:Ks8d4c7h:16bit:10:5 3way:Th9h6c2s:16bit:10:5 3icm:Ks8d4c7h:16bit:10:5 3way:Ks8d4c:16bit:4:2"
    # 1. what the Mac runs now (phases off) against the base: must not be slower
    scripts/bench.sh lock --quiet -- snake results/cpu_speed_2026-12-23/ab.py $B "THETA_RIVER_PHASES=0 $N" 7 11 mac_off.jsonl $(echo $SPOTS)
    # 2. the phases off against on: decides the default
    scripts/bench.sh lock --quiet -- snake results/cpu_speed_2026-12-23/ab.py "THETA_RIVER_PHASES=0 $N" "THETA_RIVER_PHASES=1 $N" 7 11 mac_on.jsonl $(echo $SPOTS)
    cargo test --release -p theta-postflop --lib terminal_speed -- --ignored --nocapture

Rule for the result: turn the phases on for arm64 (`PHASES_DEFAULT` in `src/kernel.rs`) only if no row of run 2 is slower. If
heads-up loses and 3-way gains, the heads-up condition is `fast::river_in_phases` and the 3-way one `multiway::river::in_phases`.
The fingerprints must match in every row.
