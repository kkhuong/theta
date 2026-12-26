# Independent review of theta-cpu-micro (2026-12-24)

Reviewed: `4a2f780d...fac16a4b` (3 commits), by an agent that did not write it. Fixes are separate commits on the same branch, and the reviewed
tip of `theta-cpu-speed-1223` (67bbcbfa) is merged in, so every check marked "merged tip" covers both stages.

**Verdict: ready to merge.** Engine code reviewed at 2436c02d (stage 1 merged in); only comments, tests, scripts and documents changed since.

No wrong answer and no unsound `unsafe` site was found. What was wrong is in the checks around the code.

## Found and fixed

| # | finding | fix | shown by |
|---|---|---|---|
| 1 | **CI's Kani job would have failed.** Every arena proof's program contains the new `ask_huge_pages`, which `safety/kani_harnesses.toml` did not list; `check-arch.sh` does not see this, only the `reach` step after a Kani run does. | listed under `arena_common` | `kani_plan.py reach`: 2 problems on the 2 proofs tried before, 0 on all 8 after |
| 2 | **The AVX test did not cover what it said.** The f32 it widened were never subnormal, and there was no -infinity and no NaN input. A planted `wide` that flushes subnormals to zero passed. | whole random bit patterns, f32 subnormals, both infinities, NaN, the ends of the range, 1 to 8 lanes | `vector_lanes_match_the_arrays` fails with that bug now |
| 3 | **The unsafe gate never ran the AVX code.** `unsafe-checks.sh` builds for the plain target, where the module is compiled out, under Miri and under AddressSanitizer; the site list said Miri could not run it. It can. | on x86-64 a second run with `-C target-feature=+avx` for `simd.rs` | both runs pass |
| 4 | Two files conflicted with stage 1's reviewed tip (`examples/cpu_speed.rs`, `docs/PLATFORMS.md`). | merged, both sides kept | - |
| 5 | **"A flop solve about 7 % faster" does not repeat.** Huge pages save one slow first iteration per solve; for the solve to 0.3 % quoted that is about 2 % (three quiet pairs: 0.97, 0.98, 0.99). | README, `PLATFORMS.md` and the comment in `arena.rs` say 2-3 % | Timings, below |
| 6 | The README said arm64 runs stage 1's code unchanged. Linux on arm64 does ask for huge pages. | README | - |

## The unsafe sites

- **`ask_huge_pages`** (1 site): called once, by `os_map`, on the mapping it has just made, before anyone else has the pointer; `mmap` returns a page
  boundary and the length is the mapping's. The return value is ignored and nothing reads `errno` afterwards.
- **`avx::reg`, `arr`, `wide`** (3): same sizes, asserted; every bit pattern is valid on both sides; `transmute_copy` reads unaligned when the target's
  alignment is larger. They work on copies or a shared reference, so there is nothing to alias.
- **`avx::add`, `sub`, `mul`, `wide`** (4): the module exists only where the whole build has AVX. The portable build has no path to it and there is no choice at
  run time inside a program: the portable program starts the v3 one only after checking every v3 feature, and a v3 or native program stops with a message on a processor that
  lacks one (`x86_level::select_build`, first in `main`). Such a build needed AVX before this branch too.
- No fused multiply-add: `mul` then `add` stay two roundings, in v3 and native builds.

## Same bits

`examples/phase_bits.rs` (stage 1's review) hashes random whole solves: 2 to 4 players, rivers to small flops, every storage, ICM, rake,
bunching, nodelocks before and during the solve, pruning, warm starts, saves, the averaging variants, 1 to 4 threads.

| compared | seeds | same | different | skipped (over 8 s) |
|---|---|---|---|---|
| merged tip portable, merged tip v3, stage 1 v3 | 5001-5127, 5129-5900 | 842 | 0 | 57 |
| merged tip native (AVX-512 processor), merged tip v3 | 7001-7120 | 109 | 0 | 11 |

Seed 5128 was stopped after a minute. Knockout bounties are not among the spots; the kernels see them as payoffs by class, as ICM.

## Planted bugs

| planted | caught by |
|---|---|
| `sub` with its operands swapped | `vector_lanes_match_the_arrays`, `lanes_give_the_single_bits` (both engines) |
| `wide` with two lanes swapped | the same three |
| `mul` loses its last bit | `vector_lanes_match_the_arrays` |
| `wide` flushes subnormals | missed before, `vector_lanes_match_the_arrays` now |
| no `madvise` | `a_big_arena_asks_for_huge_pages` |

The portable build cannot catch the first four. CI's v3 job runs theta-postflop's tests, so it does.

## Huge pages

Stage 1 against this branch at fac16a4b, 4 threads, this machine (Linux 6.18, `enabled` and `defrag` at `madvise`), three runs each:

| case | stage 1 | new |
|---|---|---|
| flop Kh7d2c f32, 3 iterations | 1.80-2.15 s | 0.64-0.71 s |
| the same, huge pages `never` | 2.01-2.17 s | 1.97-2.01 s |
| the same, `prctl(PR_SET_THP_DISABLE)` | 1.87-2.02 s | 1.89-2.13 s |
| the same, 11 GB of memory with every other 4 KiB page freed | 1.77-1.92 s | 0.57-0.82 s |
| the same in a memory cgroup: peak | 969 MB | 969-971 MB |
| lowest limit tried that it finishes under / highest it is killed at | 971 / 963 MB | 971 / 963 MB |
| 2,000 rivers one after another | 0.38-0.43 s | 0.40-0.60 s |
| 500 rivers, 24 runs each: peak | 4-6 MB | 4-6 MB |
| 60 turns one after another | 0.73-0.77 s, 9-10 MB | 0.73-0.74 s, 10 MB |
| 200 narrow turns one after another | 0.42-0.47 s, 6 MB | 0.39-0.46 s, 6-7 MB |
| 24 turns kept, then every other dropped | 144 MB, then 82 MB | 144 MB, then 82 MB |
| 40 larger turns (9.8 MB arenas) one after another, 1 iteration each, 5 runs | 1.38-1.50 s, 26-27 MB | 0.29-0.32 s, 27 MB |
| 12 of them, 30 iterations each, 5 runs | 1.56-1.59 s, 27 MB | 1.22-1.26 s, 27 MB |
| 20 turns built, not solved | 27 MB | 27 MB |
| a turn with the root nodelocked to one action | 23-24 MB | 24 MB |

- **Rivers and the two rows of small turns:** their arenas are under 2 MiB, so nothing is advised (`strace`) and the code is the same; the one 0.60 s run is noise.
- **The memory planner** counts the arenas whole, so huge pages cannot pass its estimate. They can only bring memory in earlier, where a tree is touched in part.
- **Freed memory** goes back: with every other of 24 turns dropped, the memory cgroup itself falls from 143-144 to 81 MB in both builds (3 runs each).
- **Fork:** the programs start others with `exec`, nothing keeps running on a forked copy of an arena.
- The fragmented case still had free blocks elsewhere (51 compaction stalls, no fallback); a machine with no free memory at all was not tried.

## Timings

Repeated on another machine of the same kind (4 vCPU Xeon 2.1 GHz, x86-64-v3 release builds, `rotate.py`, 9 rounds, nothing else running; `raw/review.jsonl`),
median of the paired ratios:

| spot | part | stage1 (ms) | new (ms) | ratio |
|---|---|---|---|---|
| 3icm Ks8d4c7h 16bit | first iteration | 241.41 | 146.83 | 0.59 (0.56-0.68) |
| 3icm Ks8d4c7h 16bit | a later iteration | 133.38 | 116.94 | 0.91 (0.86-0.91) |
| 3icm Ks8d4c7h 16bit | a check | 276.09 | 224.94 | 0.85 (0.80-0.90) |
| 3icm Th9h6c2s 16bit | first iteration | 221.57 | 138.62 | 0.63 (0.60-0.64) |
| 3icm Th9h6c2s 16bit | a later iteration | 117.85 | 114.66 | 0.91 (0.90-0.94) |
| 3icm Th9h6c2s 16bit | a check | 262.98 | 241.45 | 0.89 (0.88-0.95) |
| 3way Th9h6c2s 16bit | first iteration | 147.46 | 92.83 | 0.66 (0.58-0.73) |
| 3way Th9h6c2s 16bit | a later iteration | 82.49 | 78.59 | 0.98 (0.97-1.02) |
| 3way Th9h6c2s 16bit | a check | 142.60 | 139.43 | 0.94 (0.93-1.01) |
| hu Th9h6c 16bit | first iteration | 594.94 | 152.34 | 0.26 (0.24-0.27) |
| hu Th9h6c 16bit | a later iteration | 162.42 | 158.07 | 0.98 (0.94-1.02) |
| hu Th9h6c 16bit | a check | 122.72 | 115.08 | 0.98 (0.94-1.00) |
| hu Kh7d2c5s f32 | first iteration | 39.36 | 8.29 | 0.22 (0.21-0.23) |
| hu Kh7d2c5s f32 | a later iteration | 3.80 | 3.76 | 1.00 (0.97-1.02) |
| hu Kh7d2c5s f32 | a check | 3.11 | 3.25 | 1.04 (0.94-1.08) |

They support the README: ICM 5-12 % (here 9 % on iterations, 11-15 % on checks), the first iteration 0.22-0.66, heads-up unchanged. **Chip EV 3-way is
within noise on iterations** (0.98). Every table of the README that has a raw file was rebuilt from it with `tables.py`: all rows match, no
fingerprint differs.

`pf_perf flop_small`, 16-bit, 130 iterations to 0.298 % of the pot, order swapped in the second pair: 33.17 / 34.56 / 33.23 s before, 32.47 / 33.53 / 32.76 s after.

## Suites

- **Trial merge** of main 78287e6b, the nine READY branches in their order and the merged tip: no conflicts. Full workspace suite (portable, fast-test
  profile, no doctests): **1,801 passed, 34 skipped**. `path-scan`, `secret-scan`, `check-docs` and `pre-ci.sh --no-clippy` pass on it.
- **Merged tip, v3 build:** the six crates of CI's v3 job 980 passed, 13 skipped; the whole of theta-api 386 passed, 14 skipped.
- **`checked-kernels`** (safe arenas and plain arrays; v3 build): theta-postflop's library tests and `river_phases` 187 passed, 8 skipped.
- Miri: the arena, simd and sweep tests, and the AVX lanes with `+avx`. AddressSanitizer: the same, and both engines' river tests with `+avx`. Kani 0.68.0: the eight arena proofs, `reach` 0 problems.
- Clippy on theta-postflop, all targets, portable and v3, with and without `checked-kernels`: the same 117 warnings as stage 1's tip, none new.
- `cross-check.sh --all-targets`: Windows (msvc, gnu), Linux arm64, macOS (arm64, x86-64): no errors, no warnings.
- `check-arch.sh --strict`: 0 violations. No attribution lines in the commits.

## Unchecked

- Speed on Linux arm64 (64 KiB pages included), on bare metal and on AMD; public CI; Metal and CUDA (the branch touches no GPU code).
- Doctests, and clippy on the crates this branch does not touch.
- Large flops in the random solves (skipped for time).
