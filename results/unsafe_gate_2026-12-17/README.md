# The unsafe gate and the burn-down to 0 (2026-12-17)

The order after the refactor ([docs/ROADMAP.md](../../docs/ROADMAP.md), "Order after the refactor", item 1):
the safety layer and its tooling first, every `unsafe` site behind a gate, and the older sites burned down to 0
before the micro-optimisation pass. Branch `theta-unsafe-gate` (slot c), from main f97c739. Machine: M3 Pro, 18 GB,
shared with other slots (builds at 4 threads). Correctness with the `fast-test` profile; timings with `--release`
under the benchmark lock (`scripts/bench.sh ab`). Postflop cases have no ante (the pot is dead money at the root).

Merges: `9132f1f` (theta: merge theta-unsafe-gate: the gate, the burn-down to 0, checked-kernels, docs; with
`4020664`, a test literal fixed for the raise levels merged meanwhile), then this results and follow-up merge.

## The gate

- **`safety/unsafe_sites.toml`**: every site, grouped by item (the path of enclosing modules, impls and functions:
  `<Row as Deref>::deref`, `stop::install`, `platform::extern`), with `sites` (the count), `safety` (the invariant),
  `safe_variant`, `diff_test`, `miri`, `kani`, `asan` (lists of test names, or a reason `"none: ..."` of four words
  or more), and `validation` for a module that maps files.
- **`scripts/check_unsafe.py`** (snake; well under a second): finds every site in every `.rs` file under `crates/`
  (src, tests, examples): `unsafe` blocks, `unsafe fn` / `impl` / `trait`, `#[unsafe(..)]` attributes and FFI
  declaration blocks (`extern "C" { .. }`, which edition 2024 calls `unsafe extern`); function-pointer types are not
  sites. Comments and string literals are blanked first. It fails on a site missing from the file, a wrong count, a
  missing or empty field, a test name with no `fn NAME` in the crate, a too-short reason, a site without its
  `// SAFETY:` comment right above its statement (`# Safety` doc for an `unsafe fn`), a stale entry, and a
  burn-down list that grew against the merge base with origin/main or gained an item.
- **Where it runs**: `scripts/check-arch.sh` group 8 (so `test-affected.sh`, `integrate.sh` before every push, and
  CI, with python3 where snake is not installed), and theta's `.githooks/pre-commit` (every branch).
- **Heavy checks**: `scripts/unsafe-checks.sh` runs Miri and AddressSanitizer on the modules of given files
  (`--changed BASE`: those with unsafe sites changed since BASE; `--all`; `--asan-suite`: the workspace).
  `scripts/integrate.sh` runs `--changed origin/main` after check-arch when a merge touches such a module.
- **clippy**: `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block` evaluated and **enabled** (denied, as
  `#![deny(..)]` in each module with unsafe sites: sweep, arena, gpu, gpu_rt, mapped, theta-runtime os / scoped,
  theta-pio os, theta-script snapshot). Workable everywhere: multi-operation blocks were split, one operation and one
  `SAFETY` comment each (the GPU runtime's two big blocks became 19 small ones). Also checked for Windows and Linux
  targets (`cargo clippy --target x86_64-pc-windows-msvc / x86_64-unknown-linux-gnu`, stub C toolchain as
  `scripts/cross-check.sh`): two Windows blocks with two calls each were split.
- **`checked-kernels`** (features of theta-postflop and theta-preflop): the safe variant of every fast path that has
  one: the showdown sweep's bounds-checked twin (`sweep::showdown_into_checked`), the arenas' safe twin
  (`arena_checked`: rows, node bodies and lists in their own `Vec` / `Box`, the same API and accounting), and the
  preflop table cache read into the heap (`mapped::read_heap`). Whole suite on it: see "Checks".
- **ASan builds** get `--cfg theta_asan`: arena blocks and chunks then come from the global allocator (which ASan
  tracks) instead of `mmap` (which it does not); Kani builds do the same.

## Burn-down by module

Sites as the gate counts them (blocks, unsafe fn / impl, FFI blocks). "Before" is main f97c739; the gate's own first
count found 74 older sites (the roadmap's "~85" was an estimate). Splitting multi-operation blocks raises a module's
count without adding any unsafe operation.

| Module | Before | Removed (safe code) | After (proven) | How |
|---|---|---|---|---|
| theta-postflop `simd.rs` | 12 (burn-down) | **12** (all) | 0 | The NEON / AVX2 versions of regret matching and the two updates, never called by the kernel: LLVM's auto-vectorised scalar loops were as fast or faster (results/kernel_2026-12-14.md, +-5 % or slower). Removed; the scalar references stay, `simd_bench` times ref vs fused |
| theta-preflop `native/mapped.rs` | 6 (burn-down) | **2** (`as_bytes`, the offset in `Doubles::mapped`) | 4 | The byte view became `byte_chunks` (to_ne_bytes in 8192-value chunks: cache writing only) and `map[HEADER..].as_ptr()`. Kept: the mapping, the `f64` view (`Deref`), `Send` / `Sync`; validation at load moved into `check()`, safe variant `read_heap` |
| theta-postflop `arena.rs` | 35 (burn-down) | **3** (`Arena::row`, `NodeArena::take` offsets, `Seq::truncate`'s offset) | 40 | Offsets became `wrapping_add` + `NonNull::new` (build time, not the solve loop). Kept: allocation, `Deref`, drops, `Send` / `Sync`; split to one operation per block (+8), the os_map / os_unmap helpers got inner blocks. Safe variant `arena_checked`; `Zeroable` (sealed) bounds the element types |
| theta-postflop `gpu_rt.rs` | 14 (burn-down) | 0 | 31 | Vendor FFI, no safe form. The two big blocks (open, compile: 19 calls) split into one call each |
| theta-postflop `gpu.rs` | 7 (burn-down) | 0 | 11 | Metal FFI and shared-buffer views, no safe form; `slice` became an `unsafe fn` with a length check (finding 1), so its two callers got blocks |
| theta-postflop `sweep.rs` | 9 | 0 | 14 | Kept (K72r +2.9 % CPU checked, phase 6). Split to one read per block; checked twin added |
| theta-runtime `os.rs` | 23 | 0 | 36 | +5 moved in from the examples and the soak test (`peak_rss_bytes`, `malloc_size`, `footprint_after_relief`), +8 from splitting (sigaction setup, pipe flags, Mach host port, Windows handle) |
| theta-pio `os.rs` | 13 | 0 | 16 | Split (sysctl's three calls, the Windows handle) |
| theta-runtime `scoped.rs`, theta-script `snapshot.rs` | 3 | 0 | 3 | Unchanged; entries added |
| examples `exp_bench.rs`, `pf_mem.rs`, theta-api `tests/soak.rs` | 7 | **7** | 0 | Their own `getrusage` / `malloc_size` / `proc_pid_rusage` FFI (exp_bench with a hand-written `struct rusage`) replaced by the safe wrappers in theta_runtime::os |
| **Total** | **129** (74 on the burn-down list) | **24** | **155**, all listed | burn-down list 74 -> 56 (first merge) -> 0, `safety/burndown.txt` deleted |

## Kani

**Evaluated and adopted.** Kani 0.68.0 installs on this Mac without system changes: `cargo install --locked
kani-verifier && cargo kani setup` (a 1.5 GB bundle and its pinned nightly in ~/.kani; setup also updated rustup
itself, 1.29.3 -> 1.29.4). It found an out-of-bounds read in a deliberate test harness at once. In theta-postflop it
first hit an internal compiler error (`kani-compiler/src/intrinsics.rs:243`) on the fast kernel's thread-local
scratch pool; `Buf64` uses a plain vector under `cfg(kani)`, after which the crate compiles. Harnesses (`#[cfg(kani)]`,
run with `cargo kani -p theta-postflop --harness NAME`):

| Harness | What it would prove | Result on this Mac |
|---|---|---|
| `arena_rows_stay_in_their_block` | any capacity <= 4 and two rows of 0-3 entries (spills included): rows inside their block, disjoint, every entry written and read back | **out of memory**: CBMC ran 50 min (8 min of solving, the rest swapping on a shared 18 GB machine) and gave up; a first version with 3 rows of 0-4 the same after 10 min |
| `node_places_are_aligned_and_in_their_chunk` | any capacity <= 64, a u8 box, 0-3 u64 list, a u32 box: aligned, inside the chunk, values read back | stopped after 35 min without an answer |
| `sweep_scans_stay_in_bounds` | up to 3 hands a side, symbolic strengths / indices / cards / `same`, reach 0: every scan, `wu`, `same`, `out` and card-sum read in bounds | stopped after 50 min without an answer (a first version with every float symbolic: 35 min, none) |
| `sweep_card_sums_stay_in_bounds` | up to 2 hands a side, reach 1: the card-sum writes in `add` | not run (queued behind the above) |

**Verdict**: Kani works here for small, allocation-free code (a slice-index harness verifies in 2 s and catches an
off-by-one), but theta's unsafe code sits behind `Arc`, `Vec` and floating point, whose models make CBMC run out of
memory or time on this machine even at tiny bounds. The harnesses stay in the code (`#[cfg(kani)]`) for a bigger
machine or a later Kani; the entries' `kani` fields say "none" with this reason, and Miri on the random-operation
differential tests, ASan and the per-read `debug_assert!`s carry the proof. Kani is not run by integrate.sh.

### Split into small harnesses (2026-12-22)

On GitHub's ubuntu-24.04 runner (4 CPUs, 16 GB) the weekly run of 2026-12-21 timed out at 60 minutes on both sweep
harnesses. The four were replaced by 25 harnesses that each prove one property over a small concrete input (the doc
comments of the `proofs` modules in arena.rs and sweep.rs say what each proves and its bounds); together they cover
what the four claimed. Kani moved to `.github/workflows/kani.yml` (called by ci.yml's `kani` job with the same
triggers; `scripts/ci-branch.sh REF --prefix kani` runs it alone), one job per group of `scripts/unsafe-checks.sh`
(`--kani-group G --kani-heavy`), each harness under 15 minutes; a failure fails the workflow (no group is
`continue-on-error` any more). "Heavy" now means only that a harness takes over a minute on CI: the 8 such run on the
Mac only with `--kani-heavy`, never in integrate.sh's `--changed` runs.

What made the old ones slow, and the fixes:
- **Symbolic sizes** (hand counts, vector lengths built with `push` in loops of symbolic length): every harness now
  takes concrete sizes (`MvT`: exactly M of our hands and T of theirs, M, T in 1..=3, both seats).
- **The 2^20-entry spill block** of the row arena: the row harnesses use `Arena::with_block_limit` (blocks of at most
  4 entries, the same `row` code); one harness keeps the real spill (`arena_spill_block_holds_its_row`).
- **Floating point**: Kani checks every float addition for NaN, so float work that reaches no index still costs
  (1.2 M SAT variables for the smallest scan harness). `showdown_into`'s parts became functions of their own (`add`,
  `minus_cards`, `values_into`, inlined, no change in behaviour) and are proved apart: the helpers for any finite
  numbers, the values pass with fixed sums. The scan harnesses replace the three with stubs (`#[kani::stub]`, so Kani
  runs with `-Z stubbing`) that assert the precondition each is proved under and do no float work.
- **Symbolic strengths on both sides**: with 2 or more of our hands the sweep's group bounds into our list were
  symbolic and 2v1 ran past 15 minutes even without floats. Our strengths are now fixed per tie pattern (every
  pattern of 1-3 hands: 2,4,6 / 2,2,4 / 2,4,4 / 2,2,2 ...) and the opponent's range over 1..=7, which still gives
  every order of their hands relative to ours (the sweep only compares strengths).
- A gap in the old proof: `sweep_scans_stay_in_bounds` ran with every reach 0, so `cum` stayed 0 and `showdown_into`
  returned before its last loop: the `same`, `reach_o` and `out` reads it claimed were never checked by it (only by
  `sweep_card_sums_stay_in_bounds`, up to 2 hands, which never finished). `sweep_values_stay_in_bounds_*` now prove
  them.

| Group | Harnesses | Each on CI (run 51187233293, compile and proof) |
|---|---|---|
| arena | `arena_row_stays_in_its_block`, `arena_rows_do_not_overlap`, `arena_spill_block_holds_its_row` | 21 s, 96 s, 10 s |
| node-arena | `node_boxes_are_aligned_and_in_their_chunk`, `node_seq_is_aligned_and_in_its_chunk` | 34 s, 93 s |
| sweep-reads | `sweep_add_stays_in_bounds`, `sweep_minus_cards_stays_in_bounds` | 23 s, 6 s |
| sweep-scans | `sweep_scans_stay_in_bounds_MvT`, M, T in 1..=3 | 1vT 31-50 s, 2vT 74-119 s, 3vT 342-456 s (whole job about 26 min) |
| sweep-values | `sweep_values_stay_in_bounds_MvT`, M, T in 1..=3 | 5-17 s each |

All 25 passed in run 51187233293 (2026-12-22, 27 minutes with the queue; the longest harness 7.6 minutes). The first
CI run (51009998764) also caught the helper harnesses' first form: Kani's NaN check failed on `inf - inf`
with unconstrained floats (not a bounds failure; real reaches and sums are finite, so the inputs are now assumed
finite). On this Mac Kani is still not run (disk and memory are shared with other agents); CI proves it.

Later the same day (results/kani_speed_2026-12-22): 58 harnesses (the scans one per tie pattern and seat, `node_seq`
one per list length), contracts for `add` and `minus_cards`, one build and four provers per CI job, jobs planned by
measured time, and only the harnesses whose covered code changed on a pull request or main's push
(safety/kani_harnesses.toml): every harness in under 5 minutes on CI.

## Miri

`scripts/unsafe-checks.sh --all --miri-only` (nightly 2026-12-16, aarch64-apple-darwin), log [miri.log](miri.log):

| Crate, filter | Passed | Ignored under Miri (reason in the attribute) |
|---|---|---|
| theta-postflop `arena simd:: gpu_rt:: fast::tests::showdown fast::tests::sweep` (feature gpu-rt) | 14 | 4 (two turn-tree tests: hours; dlopen x2) |
| theta-preflop `native::mapped::` | 2 | 4 (file mapping, file system) |
| theta-runtime `os:: scoped::` | 4 | 2 (foreign calls) |
| theta-pio `os::` | 0 | 3 (foreign calls, asm, strerror) |
| theta-script `snapshot` | 1 | 0 |

New under Miri: `arenas_match_on_random_operations` (the arena and its safe twin on random operation sequences:
3 seeds x 60 steps there), `checked_handles_have_the_arena_sizes`, `sweep_matches_checked_on_random_inputs` (one
random river board). No undefined behaviour. (The first Miri run used the old filter `arena::`, which no longer
matches the module now called `arena_fast`; the filter is `arena` since, in the script and docs/agents.md.)

## AddressSanitizer

Nightly 2026-12-16, `-Zsanitizer=address --cfg theta_asan` (arena blocks from the allocator, so ASan tracks them; it
does not track `mmap`ed memory), checked first on a deliberate heap overflow, which it reported. Per module,
`scripts/unsafe-checks.sh --all --asan-only`, log [asan_modules.log](asan_modules.log): **all pass, no report**.

| Crate, filter | Passed |
|---|---|
| theta-postflop `arena simd:: gpu_rt:: fast::` (feature gpu-rt): the arenas, the sweep, every fast-kernel and variant test | 46 (1 ignored: a timing test) |
| theta-postflop `gpu::` (feature gpu, Metal) | 4 |
| theta-preflop `native::mapped::` (real file mappings) | 6 |
| theta-runtime `os:: scoped::` (real OS calls and signals) | 6 |
| theta-pio `os::` | 3 |
| theta-script `snapshot` | 1 |

The whole suite under ASan (`scripts/unsafe-checks.sh --asan-suite`: fast-test profile, the C dependencies built
without ASan because the system clang's ASan runtime does not link with Rust's): **stopped part-way** to free the
machine for the speed pass (2026-12-17). It finished theta-api's 28 test binaries first,
**153 tests, 0 failures, no AddressSanitizer report**, among them `golden_api` (every API operation on fixture
inputs, so every engine: preflop tables and FGS through the mapped cache, postflop solves through the arenas and
the sweep, saves, Play, Monte Carlo), `golden_formats` and `golden_ranges` ([asan_suite_partial.log](asan_suite_partial.log)).
The other crates' tests under ASan remain for a quiet window: `scripts/unsafe-checks.sh --asan-suite` (about two
hours here at 4 threads under load); the per-module runs above cover every unsafe module.

## A/B (speed effect)

`scripts/bench.sh ab` under the benchmark lock (quiet machine: load under 3 at the start; other slots ran between
repeats, so wall times are noisy and CPU time is the steadier figure), release builds of main f97c739 (`base`) and of
this branch before it merged main (d0b7ded: only this work), and that build with `--features
theta-postflop/checked-kernels,theta-preflop/checked-kernels`. Medians of 3. Raw: [ab/](ab/).

**The gate's speed effect** (`ab/gate`: base vs the branch, default features). The hot-path change is the sweep's
reads split into one unchecked read per block; the arena's offset changes run at build time.

| Case | base wall | gate wall | base CPU | gate CPU | Δ CPU | Answers |
|---|---|---|---|---|---|---|
| k72r (flop, 11 threads) | 118.33 s | 122.37 s | 1133.0 s | 1138.3 s | **+0.5 %** | identical (3b976c2f) |
| turn | 0.31 s | 0.31 s | 2.91 s | 2.91 s | 0.0 % | identical |
| river | 0.00 s | 0.00 s | | | | identical |

k72r per repeat (wall / CPU): base 120.22 / 1133.0, 114.32 / 1134.7, 118.33 / 1132.8; gate 253.45 / 1599.3 (another
slot's build started during it), 119.03 / 1138.3, 122.37 / 1137.3. Without the disturbed first repeat the gate is
within +0.4 % CPU and +3 % wall of base, inside the noise of this shared machine: **no measurable cost**.

**The safe variants** (`ab/checked`: the branch, default vs `checked-kernels`): the reason the unsafe forms stay.

| Case | default wall | checked wall | Δ wall | default CPU | checked CPU | Δ CPU | default RSS | checked RSS | Δ RSS | Answers |
|---|---|---|---|---|---|---|---|---|---|---|
| k72r | 124.51 s | 135.27 s | +8.6 % | 1140.3 s | 1303.0 s | **+14.3 %** | 4649 MB | 5356 MB | **+15.2 %** | identical |
| turn | 0.29 s | 0.33 s | +13.8 % | 2.84 s | 3.23 s | +13.7 % | 37.9 MB | 40.2 MB | +6.1 % | identical |
| treebuild (pf_mem) | 0.16 s | 1.35 s | x8.4 | | | | 201 MB | 5321 MB | x26 | node counts and bytes differ (it reports arena placement) |
| tables_warm | 0.03 s | 0.07 s | | | | | 180 MB | 357 MB | +98 % | identical |
| fgs_ft6_1 | 0.06 s | 0.11 s | | | | | 190 MB | 282 MB | +48 % | identical |

The checked build is the bounds-checked sweep (phase 6 measured that part alone at K72r +2.9 % CPU), every row and
list in its own allocation (built eagerly, where the arena maps its block and the OS supplies zero pages only when
a row is first written: treebuild builds the tree without solving it), and the preflop tables read into each
process's heap instead of shared mappings. Every answer is the same (the golden suites pass on it too); each is far
above our ~2 % bar, so every remaining unsafe site stays, proven.

## Bugs and findings

No undefined behaviour was found at run time (Miri, ASan, the differential tests). The review against the gate's
fields found five soundness holes or latent bugs, all fixed:

1. **gpu.rs `slice` was a safe function returning `&mut [T]` from `&Buffer`**, with no check of `len` against the
   buffer: any caller could make two aliasing `&mut` slices, or read past the buffer, without writing `unsafe`.
   clippy's `mut_from_ref` (a deny-by-default correctness lint) flags it, but CI's clippy never builds the `gpu`
   feature. Now an `unsafe fn` taking `&mut Buffer`, the length asserted, each caller with its SAFETY note.
2. **gpu_rt.rs read C strings with `CStr::from_ptr`** from buffers the driver fills (the device name, the compile log
   of exactly the size the driver reported): a driver that does not NUL-terminate would make it read past the
   buffer. Now `CStr::from_bytes_until_nul` inside the buffer (and the name buffer's last byte forced to 0).
3. **arena.rs handed zeroed memory out as any `T: Copy + Default`** (`Block::zeroed`, `Row::zeros`): sound for the
   f32 / i16 / u16 it is used with, unsound for a `Copy + Default` type whose all-zero bit pattern is not a value.
   Now bounded by a sealed `Zeroable` trait (f32, f64 and the integer types).
4. **The examples and the soak test carried their own FFI**, `exp_bench` with a hand-written `struct rusage`
   layout; moved to theta_runtime::os's safe wrappers (one checked layout).
5. **Windows-only blocks** (`K32GetProcessMemoryInfo(GetCurrentProcess(), ..)` in two crates) held two unsafe calls
   each; only a cross-target clippy shows them. Split.

Tooling findings: Kani 0.68 panics (an internal compiler error in its intrinsics pass) on the fast kernel's
thread-local scratch pool (`Buf64`); under `cfg(kani)` the pool is bypassed (a plain vector, the same values for the
sweep, which writes every scratch entry before reading it). CI's clippy (`-D clippy::correctness`) fails today on
theta-pio's `eq_op` in `walk/v4_large.rs`, `walk/v4_small.rs` and `street0.rs` (main, not this branch's code; left
as found).

## Checks

- Full suite, default features (nextest, fast-test, 4 threads): **1168 passed**, 14 skipped (before merging main).
- Full suite with `--features theta-postflop/checked-kernels,theta-preflop/checked-kernels`: first run 1160 passed,
  8 failed: the two golden suites differed only in memory figures (every leaf of every API golden classified:
  `memory_bytes*`, `memory_mb*`, `bytes`, and a report's "MB per tree" text; no answer), because the safe
  `NodeBox` was 8 bytes against the arena handle's 16; four tests that check where the arena puts rows; two
  preflop tests asserting the tables are mapped. Fixed: the safe `NodeBox` carries a padding word (sizes asserted
  by `checked_handles_have_the_arena_sizes`), the arena-layout tests are ignored under the feature with the reason,
  the two preflop asserts expect the heap there. So the safe variants give the same answers, bit for bit, on every
  golden (API, CLI, UPI, formats).
- GPU tests (`--features gpu,gpu-rt`, Metal on this Mac): 10 passed, including the agreement tests and
  `shared_arenas_match_copies_bit_for_bit` on the arena-wrapping path.
- clippy with the two unsafe lints denied: clean for theta-postflop (default, `gpu`, `gpu-rt`), theta-runtime,
  theta-pio, theta-script, theta-preflop on aarch64-apple-darwin, x86_64-pc-windows-msvc and x86_64-unknown-linux-gnu.
- check-arch --strict: 0 (group 8, the unsafe gate: 155 sites in 89 items, all listed, burn-down 0).

## Open questions for the owner

1. **The monorepo's pre-commit hook** (`~/Code/.githooks/pre-commit`) hands commits only to hand-vault's and pie-rs's
   hooks, not theta's, although docs/reference/updates.md says it does. theta's hook now runs the static gate (and
   bumps the version on main), but it only runs once the root hook's loop includes `theta` (a one-word change to a
   root file, outside theta's paths, so not made here). Default: not changed; the gate still runs in check-arch
   (test-affected, integrate before every push, CI).
2. **CI** runs the static gate with python3 (snake is not on the runners); the heavy checks (Miri, ASan, Kani) run
   only locally in integrate.sh. Default: kept local (nightly and Kani are not in CI); a nightly CI job could run
   `scripts/unsafe-checks.sh --all`.
3. **Kani in integrate.sh**: not run automatically (each harness takes minutes, the sweep's much longer, and Kani is
   a 1.5 GB install). Default: run by hand when an entry's `kani` list changes or its module's unsafe code changes.
