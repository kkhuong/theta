# Independent review of theta-cpu-speed-1223 (2026-12-24)

Reviewed: 4a2f780d (8 commits on 2359bb3fa), by an agent that did not write it. Fixes are separate commits on the same branch.

**Verdict: ready to merge**, with the phases off on arm64. Engine code reviewed and tested at 4239b81a (later commits: this file only). Speed on Apple
silicon is unmeasured, also of the small changes that stay on there (below).

## Found and fixed

| # | finding | fix (commit) | test |
|---|---|---|---|
| 1 | **No switch for Apple silicon.** arm64 would have run the phases untimed, heads-up and 3-way. | `kernel::phases`: off by default on arm64 (`PHASES_DEFAULT`), `THETA_RIVER_PHASES=1` / `0` or `set_phases` anywhere (523981d7) | `tests/river_phases.rs`: 30 random whole solves, on against off, on every target |
| 2 | **The 16-bit encoder was a slowdown on arm64.** NEON converts f32 to i16 with saturation on vectors, so the old nearest-rounding loop was already fast there: 0.35 cycles per entry against 0.94 for the new one (llvm-mca, apple-m1 model, not a measurement). It is the default for heads-up 16-bit regrets. | arm64 keeps the cast; it still gets the dither's running sum, whose loop is a vector one there (1e8c4b21) | `row_fills_give_the_plain_codes`, also under qemu |
| 3 | **The scratch grew with the river subtree.** A river of 1,220 decisions took 35 MB in 16 bits against 9 before, per thread, outside every estimate; the README said "whatever the tree's size". It also ran slower than it should. | a subtree of more than 256 action rows goes node by node until its children fit, heads-up and 3-way; the buffers no longer double their length (ad4e7f0f) | `large_rivers_are_walked_in_parts`; `river_phases` cuts its solves at 9 rows too |
| 4 | **Planted bugs nothing caught:** a 3-way lane using another lane's noise bound (`SNAP`), `no_reach` looking at a row's first 32 entries only, and the folded ICM payoffs in `Route` in the wrong order. | tests only: lanes of very different reaches and payoffs; a lone reach at every place of a row; every routed kernel against brute force | `multiway::river::tests::lanes_give_the_single_bits`, `a_lone_reach_is_seen_anywhere_in_a_row`, `routed_kernels_give_the_brute_values` |
| 5 | The branch's new files were not in rustfmt's form. | formatted (941aab6e) | - |
| 6 | The Mac commands compared base and new only, so a slow result could not be told from the refactor around the walk. | `ab.py` also compares two settings of one build; the README's Mac section has both runs | - |

No wrong answer was found in the code as submitted.

**The fixes were read by a third agent** (4a2f780d to the docs commit). It found no wrong answer, skipped update or double visit, and these gaps, fixed since:
two unit tests compared node by node with itself where the phases are off (arm64's default; they now turn the phases on, and two bugs planted with
the variable at 0 fail them); the 24 solves of `river_phases` never reached the row bound and covered 8 of 12 variants (now 30 solves, each at 256 and
at 9 rows, every variant); `phases()` could overwrite a `set_phases` made at the same moment; `fits` counted subtrees nobody reaches. That last
commit was tested, not read again by another agent.

## Bit identity

`examples/phase_bits.rs` turns a seed into a random spot and hashes the whole solve: every regret and sum, every hand's EV, best responses,
exploitability, several times on the way. It covers 2, 3 and 4 players; rivers, turns, small flops; paired, monotone and playing boards;
one-hand to wide ranges, even and uneven weights; f32, 16-bit, compact, low memory; all 12 heads-up and 10 of the 11 3-way variants (not
MCCFR, which does not use these walks); pruning, rake with and without cap, ICM, bunching weights, suit isomorphism; nodelocks before and
in the middle of a solve, some leaving lines without reach; incentives; saves read back; warm starts; 1 to 4 threads.

Three programs per seed: the base build, the new build with the phases, the new build without.

| seeds | same in all three | different | skipped (over 5 s) |
|---|---|---|---|
| 1-1600, before the last engine commit | 1,469 | 0 | 131 |
| 2001-2900, the final engine code | 817 | 0 | 83 |
| 24 skipped ones again, up to 100 s (before the last engine commit) | 19: ten 3-way flops, eight heads-up flops, one 4-player river | 0 | 5 |

arm64 (cross-compiled, qemu): six seeds give x86's fingerprints with the phases off (the default there) and on; `river_phases`, the lane
tests, the phase tests and the encoder tests pass.

**Bunching** does go node by node: both gates test it (`g.bunching.is_none()`, `ctx.bunching.is_none()`), and the bunching spots above match the base.

**The encoder's edges** (NaN, both infinities, -0.0, subnormals, overflowing factors, both dithers) are covered by `row_fill_tests` against the plain
casts; the reasoning holds too: the clamp keeps the sum under 2^24, where the f32's low 16 bits are the code.

## Planted bugs

| planted | unit tests | `river_phases` |
|---|---|---|
| heads-up: two showdown lanes swapped | caught | caught |
| heads-up: a full batch's last fold skipped | caught | caught |
| heads-up: a child gets its parent's reach | caught | caught |
| heads-up: a stale entry in the best response's reach | caught | caught |
| heads-up: a lane without reach gives -0.0 | caught | not caught (no such lane arises in a solve) |
| 3-way: a payoff from another lane (`two_way`) | caught | caught |
| 3-way: a runout keeps a hand its card blocks | caught | caught |
| 3-way: one job of a batch of three skipped | caught | caught |
| 3-way: another lane's noise bound (`sweep_u`; then `two_way`, `semi`, `folded_showdown`) | missed, caught now | not caught |
| 3-way: kernel scratch not cleaned | not caught | caught |
| 3-way: ICM weights of the neighbouring lane | not caught | caught |
| 3-way: folded ICM payoffs in the wrong order | missed, caught now | not caught (both walks use the route) |
| encoder: dither one entry late; top code lost | caught | not caught (both walks encode alike) |
| `no_reach` sees a row's first block only | missed, caught now | not caught (both walks use it) |

## Timing on x86

A shared 4-vCPU cloud VM (Xeon, 2.3 GHz), x86-64-v3 release builds, interleaved, a fresh process per run, medians of paired ratios
(lowest-highest); the new build has the 256-row bound. "Off" is `THETA_RIVER_PHASES=0`. Ante: as the README's spots (dead pot heads-up; BB ante
1 bb on top 3-way).

| spot | threads, pairs | iterations, on | checks, on | iterations, off | checks, off |
|---|---|---|---|---|---|
| hu turn Kh7d2c5s f32 | 4, 5 | 0.77 (0.67-0.86) | 0.53 | 1.06 (0.90-1.24) | 0.99 |
| hu turn Kh7d2c5s 16-bit | 4, 5 | 0.62 (0.52-0.90) | 0.65 | 0.88 (0.57-0.95) | 1.32 |
| hu turn Th9h6c2s compact | 4, 5 | 0.80 (0.74-0.84) | 0.82 | 1.05 (0.84-1.11) | 0.97 |
| hu turn Kh7d2c5s f32 | 1, 5 | 0.78 (0.74-0.82) | 0.70 | 1.01 (0.93-1.03) | 0.98 |
| hu flop Kh7d2c 16-bit | 4, 5 | 0.89 (0.78-0.91) | 0.97 | 0.91 (0.81-1.01) | 1.22 |
| 3-way turn Ks8d4c7h 16-bit | 4, 5 | 0.58 (0.55-0.69) | 0.47 | 0.93 (0.79-1.37) | 1.04 |
| 3-way ICM turn Th9h6c2s 16-bit | 4, 5 | 0.67 (0.61-0.82) | 0.51 | 0.87 (0.80-1.13) | 0.99 |

These runs are from before the last engine commit (the order of two tests in the walk). Again after it, 5 pairs: Kh7d2c5s 16-bit 0.62, f32 0.78; Ks8d4c7h 3-way
0.66 (0.54-0.78), ICM 0.65 (0.44-0.73); off 0.74, 1.06, 1.07 and 0.88.

The turn figures repeat the README's (0.75-0.79, 0.59-0.62, 0.58-0.60, 0.61-0.63). The one flop gained less here (0.89 against 0.75) on few, noisy runs.

**Small and narrow spots** (rivers, one thread, one core):

| spot | base, per iteration | on | off |
|---|---|---|---|
| hu, one hand against one, f32, one bet size | 1.4 us | 1.19 (0.99-1.27), checks 1.32 | 1.13 (0.99-1.20), checks 1.02 |
| hu, one hand against one, 16-bit, two sizes | 2.9 us | 1.09 (1.07-1.13), checks 1.27 | 1.11 (1.08-1.18) |
| hu, about 30 combos against 18, f32 | 2.6 us | 0.99 (0.96-1.33), checks 0.91 | 1.00 |
| hu, the same, 16-bit, two sizes | 5.9 us | 0.84 (0.82-0.86), checks 1.08 | 0.85 |
| 3-way, one hand each | 12 us | 0.89 (0.89-0.90), checks 0.59 | 1.01, checks 1.20 |
| 3-way, narrow | 130 us | 0.59 (0.58-0.59), checks 0.46 | 0.97 |

**Made slower: one hand against one hand heads-up**, by 0.2-0.3 us per iteration; a 1,000-iteration solve of it takes about 2 ms. Left as it is.

**The row bound** (heads-up river, wide ranges, one thread; time against the base, peak memory):

| river | base | at most 64 rows | 256 (chosen) | 1,024 | no bound |
|---|---|---|---|---|---|
| 322 decisions, 962 rows, 16-bit | 5 MB | 0.61, 5 MB | 0.62, 5 MB | 0.65, 9 MB | 0.65, 9 MB |
| 1,220 decisions, 3,656 rows, f32 | 13 MB | 0.74, 14 MB | 0.76, 14 MB | 0.78, 15 MB | 0.88, 26 MB |

A turn of such rivers (322 decisions each, 16-bit, 4 threads): 4,189 MB before, 4,194 MB now, 4,207 MB without the bound.

## Apple silicon

With the phases off, the Mac runs the old walk. What still differs from the base there: the dither's running sum, `no_reach` stopping at the first
block with a reach, the ICM payoff weights worked out once, and the moved code around them. On x86 the off setting is level with the base in
f32 within this machine's noise. **None of this has been timed on Apple silicon**: run 1 of the README's Mac section answers it, run 2 decides the phases.

## Checked, nothing to fix

- **README figures against `raw/`**: all 36 table rows recomputed from the raw runs; every median, range and fingerprint verdict matches. The callgrind, memory and
  `pf_perf` figures have no raw files, so they were not checked.
- **Stack:** the kernels keep up to about 40 KB of sums per call, no recursion added there.
- **Scratch and rayon:** a thread that starts another walk while it waits takes other buffers (heads-up: the slot is empty; 3-way: a stack).
- **Clippy** on theta-postflop, all targets: no warning that the base does not have (81 distinct against 82). `check-arch.sh --strict`: 0 violations.
- **Builds:** no default features, `checked-kernels`, `gpu-cubecl`; type checks of the workspace for `aarch64-apple-darwin` and `x86_64-pc-windows-msvc`, no warnings. With the GPU features on, `gpu_cubecl.rs` gives 11 unused-assignment
  warnings on macOS; the branch does not touch that file.

## Merge

Trial merge onto main 1ba1a5ce with the nine READY branches of HANDOFF.md, in their order: no conflicts. Suites on that merge (fast-test profile):

- ba1e666a (this branch at 941aab6e, eight READY branches): 422 passed, 16 ignored: all of theta-postflop, and theta-api's golden, postflop, multiway,
  bunching, nodelock, audit, storage, lock, exploit, report and study tests.
- With `THETA_RIVER_PHASES=0`, a smaller set (goldens, 3-way correctness, postflop locks and solver, the new tests): 96 passed.
- **4239b81a with the current READY list (nine branches, main 1ba1a5ce): the same tests, 427 passed, 16 ignored.**

Branches not ready yet, against the merged tree: `theta-3way-nodelocks` conflicts in `multiway/solver.rs` (the README's merge notes: the lock rule belongs in
`both_own`), `theta-reference-fuzz` in `variants.rs`, `theta-averaging-fast` and `theta-averaging-weight` in `scripts/gpu-cloud/runpod.sh` (not from this branch).
`theta-dead-rivers-test-bars-1223`, `theta-postflop-mtt-icm` and `theta-gpu-speed-1224` merge as text; they were not built together.

## Unchecked

- Speed on Apple silicon, and Metal (no Mac).
- The full workspace suite and public CI (the merge train's gates).
- Miri and Kani (no nightly toolchain; the branch adds no `unsafe`).
- Large 3-player flops in the random spots beyond the 14 that were given more time.
- The CPU / GPU crossovers of `auto` on x86, now too low (README, merge notes).
