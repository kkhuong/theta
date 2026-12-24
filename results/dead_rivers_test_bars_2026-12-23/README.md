# The dead-river GPU test on f32 terminal sums (2026-12-23)

Branch `theta-dead-rivers-test-bars-1223`, on `theta-cloud-dead-rivers-default-1223`. Tests only; no engine code. No ante (postflop spots).

`gpu_dead_rivers_tests` failed on Vulkan (an A40 and lavapipe): CubeCL's strategy was about 5 frequency points from the CPU's.

- **Not the merge**: merged and unmerged solves print the same digits.
- **Not random f32 drift either**: turn Ks7d2c4h, 60 iterations, gap to the CPU:

| run | frequency gap (points) |
|---|---|
| CPU, range weights nudged by 2^-20 to 2^-23 | 0.004 to 0.09 |
| CPU f64 reference walk | 0.10 |
| CubeCL on lavapipe | 5.42 |
| CPU with its showdown sums rounded to f32 | 5.92 |

- **Cause**: where the device's compiler breaks double-float arithmetic (`df_refusal`), CubeCL falls back to f32 terminal sums. From
  iteration 2, QQ on some rivers has regrets of about 1e-6 where the CPU has exactly 0, regret matching makes a pure
  strategy of it, and the solve settles on another equilibrium of the same quality (2,000 iterations: exploitability
  0.0255 on both, frequencies 6.4 points apart). The A40 fails the same probe, so the same cause is likely there; not run.

## The change

- Kernels with split sums (Metal, CUDA) keep the strict 1.0-point bar.
- Kernels on f32 sums are held to exploitability and EVs at 60 iterations (0.2 % of the pot) and at 400 (exploitability at most 1.5x the
  CPU's + 0.005 % of the pot, EVs within 0.005 %).
- The last-iterate check averages exploitability over stops at 280 to 320 iterations on every kernel: one stop swings with one
  bit of rounding (290 iterations: the CPU 4.80, the CPU nudged by 2^-22 11.51).

## Checks

- lavapipe: passes on the turn and the flop (558 s on 4 shared cores; `raw/lavapipe_run.txt`). The flop would also pass the strict bar (0.656).
- Owed: independent review; one CUDA and one NVIDIA Vulkan run; Metal on the Mac, where the strict bar must hold:
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests`

## After the independent review (2026-12-23)

- The review rounded the CPU's showdown sums to f32 itself and got the same effect (3.37 points at 60 and at 400 iterations), and three
  planted defects (wrong suit swap, hands shifted by one, wrong mirrors) all fail the f32-sums bar.
- The averaged last-iterate bar is too wide to see one wrong mirror. The first-iterations test (1e-6 of the pot) now runs the last iterate
  too, which has its own shader on Metal. One bar differed: the last iterate's exploitability after 2 iterations, 2e-4 of the pot (removed 2026-12-24).
  Measured on lavapipe (`raw/first_iterations_rounding_and_defects.txt`, shares of the pot; the nudge multiplies IP's weights on the
  unmerged tree, so it is rounding alone; the CPU's merged and unmerged solves are identical):

  | last iterate | exploitability, 1 it | EV, 1 it | exploitability, 2 its | EV, 2 its |
  |---|---|---|---|---|
  | merged vs unmerged | 2.7e-9 | 8.8e-9 | 2.5e-5 | 3.5e-9 |
  | unmerged, nudged 2^-22 to 2^-20 | up to 6.3e-8 | up to 1.1e-7 | 2.7e-5 to 1.5e-4 | up to 1.5e-7 |
  | planted: wrong mirrors | 1.6e-4 | 2.1e-4 | 3.3e-4 | 4.5e-5 |
  | planted: hands shifted by one | 5.3e-3 | 7.9e-3 | 3.3e-3 | 2.1e-2 |

  Both defects fail the 1-iteration bars and the 2-iteration EV bar. (Corrected 2026-12-24, next section: the 2-iteration exploitability bar
  was inside rounding and is gone, and exactly one wrong mirror is not caught. How many mirrors the "wrong mirrors" run changed is not known, its
  code was not kept.)
- The f32-sums bar never applies on CUDA: f32 sums there fail the test.
- `.github/workflows/gpu.yml` now runs `gpu_dead_rivers_tests` on lavapipe; its name filter had left them out.
- The nudged-CPU, f64-walk and f32-rounded rows of the cause table came from temporary code that was not kept.

## Second independent review and its fixes (2026-12-24)

Reviewed: d1d94636c. No wrong solved answer. Every finding was reproduced first and all were right. Engine code changed this time (`problem.rs`, `warm.rs`,
one shared helper in `fast.rs`); no kernel changed.

| # | finding | fix |
|---|---|---|
| 1 | `Game::attach_from` with a merged source and an unmerged receiver compared nothing below the river deal: other river sizes, no river all-in, even another turn card were accepted | the whole tree is compared (board, hands, pots, menus, cards, mirrors) before anything is copied, whichever side is merged; a left-out card is compared through its mirror. Other hand lists were accepted in every pair, now refused. A full receiver now also takes a suit-isomorphic source |
| 2 | a nodelock on the receiver's river stayed when the source's rivers were merged | the receiver ends with the source's attachments and nothing else |
| 3 | `warm::carry` / `transfer` found cards only among the built ones: rivers merged in the old tree alone started cold | a left-out card is read through its mirror with that mirror's hands (`fast::twin_child`, also used by `expand_isomorphic`), so the old tree is no longer expanded first. Same regrets, bit for bit, as from the expanded old tree |
| 4 | the last iterate's 2-iteration exploitability bar (2e-4 of the pot) was inside rounding: weights nudged by 2^-22 give 2.81e-4, 2^-19 2.20e-4 | no exploitability bar there; the EV bar decides (1e-6; worst nudge 1.5e-7, planted defect 4.5e-5) |
| 4 | "one wrong mirror" was said to be caught | corrected: with exactly one wrong mirror in the flop tree the EVs move by 8e-8 of the pot and the test passes. Every mirror wrong: 1.3e-3 after 2 iterations, caught |
| 5 | the nodelock test passed with every mirror at the wrong river | it also compares after 5 iterations, within 1e-5 of the pot (table below); with the defect planted it now fails |
| 6 | the Windows WARP job (`small`: rivers only) would have run turns and a flop | the three tests skip under `small`; under `medium` (lavapipe) the solved flop, the slowest, is left out |
| 7 | `isomorphic: true` on rainbow boards was not documented | `docs/USAGE.md`, the `postflop_solve` schema and the generated `docs/operations.md`, `docs/reference/solver.md` |
| 8 | fmt diffs added by the branch; "off by default" wording | formatted (only the branch's own lines); the older pages say when the default changed |

The nodelock test on lavapipe, merged vs unmerged, shares of the pot (nudges: either player's weights times 1 +- 2^-19 to 2^-23, on the unmerged tree):

| iterations | merged: exploitability, EV | worst nudge | planted: every mirror at the wrong river |
|---|---|---|---|
| 2 | 0, 0 | 1.5e-8, 2.5e-8 | 2.3e-4, 2.8e-3 |
| 5 (bar 1e-5) | 0, 0 | 3.0e-8, 2.5e-8 | 2.6e-3, 2.0e-3 |
| 20 | 0, 0 | 1.2e-7, 6.1e-8 | 1.5e-3, 5.3e-4 |
| 60 (bar 2e-3) | 0, 0 | 6.2e-6, 4.9e-6 | 1.2e-3, 2.0e-4 |

Checks (4 shared cores, `fast-test`, feature `gpu-cubecl`):

- The three new tests in `tests/dead_rivers.rs` (`attach_from_refuses_another_tree_merged_or_not`, `attach_from_drops_the_receivers_own_attachments`,
  `head_starts_read_a_reduced_tree_through_its_mirrors`) fail with the old `problem.rs` and `warm.rs` and pass now. Whole files pass: `dead_rivers`,
  `dead_rivers_default`, `iso_paired`, `runout_menus`, `symmetry`, `warm_start`, `warm_resolve`; theta-api `exploit`, `head_start`, `golden_api`;
  theta-cli `golden_cli` (its `ops_json` re-recorded: the one new `isomorphic` description).
- lavapipe: `gpu_dead_rivers_tests` passes with every spot (with the `plan_bounds` and `subtree_plan` tests 707 s); 190 s under `medium`; all three skip under
  `small`. The nodelock test with every mirror planted wrong fails, as it should.
- Type check for macOS with `gpu,gpu-cubecl,gpu-cubecl-metal` (tests too): no errors. `scripts/check-docs.sh`: passes.
- Not run: the full workspace suite, CUDA, NVIDIA Vulkan, WARP, Metal. Owed on the Mac, now with the early nodelock bar:
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests`.
- Another independent review of these fixes is owed.

## Third review: independent, of the fixes above (2026-12-24)

Reviewed: 4d31d283c, by a session that wrote none of it. **The merge of rivers is exact, and all eight fixes hold.** No wrong answer from a merged
river was found. One older bug outside the merge was found and fixed (compact storage), two gaps in the tests were closed, and one CI
failure was removed. No ante in any spot (postflop). Runpod: $0.079.

**Exactness.** Two rivers share a solution when they have the same rank, no hand of either range holds either card, and neither suit can
make a flush (at most one card of it on the turn board). Then no hand is blocked by either card and every pair of hands compares alike. What could
still tell them apart is handled: runout menus and the compact storage never merge, bunching, a river nodelock, incentives and player
models build the rivers first; rake, ICM and nodelocks above the river do not depend on the river card.

| check | result |
|---|---|
| every merged pair against the definition, with a hand evaluator written for the test | all alike |
| 222 random spots (rainbow, two-tone, monotone, paired, trips; turns and flops; rake, ICM, a nodelock; 133 with merged rivers), the answer written out on the full tree by path, reported against true exploitability and EVs | f32, 16-bit, low memory: at most 5.9e-7 of the pot apart |
| of these, 32 turns of 4,000 iterations | at most 1.5e-7 |
| node views, best responses, WHY at every river card, merged against expanded | the same |
| 1,263 API calls with the merge on and off (node, study, exploit, WHY, turn cards, locks and undo, trust; `.theta` and `.cfr` saves opened under the other setting) | no difference |

**Found and fixed**

1. **Compact storage reported too little exploitability on boards with interchangeable suits** (not the merge: compact never merges rivers; the
   bug is older than this branch). The 8-bit rows' rounding set suit twins apart. Ks7s2c4c, JTs,T9s,AA against QQ+,AK,A5s, 200 iterations: 0.664 %
   of the pot reported, 2.282 % true; now 0.398 % both. `auto` picks compact for trees that fit no other storage. All 53 compact spots of the draw
   are now within 5e-8 of the pot (`raw/review3_compact_before.txt`, `raw/review3_true_gain.txt`). `Game::tie_suit_twins`,
   `tests/compact_twins.rs`; 0.2165 s an iteration with and without it (wide flop, 4 cores).
2. **Exactly one wrong mirror is now caught** on every GPU kernel: the regrets above the rivers after 1 iteration are not diluted by how rarely a
   line is reached. Right tree 1.1e-7 to 1.6e-7, one misplaced mirror of 18,325: 2.2e-4 to 2.1e-3, bar 1e-6; 35 s on lavapipe. The test plants
   three itself.
3. **New `tests/dead_rivers_true_gain.rs`** (8 s). Five defects planted in the source: one mirror wrong, all wrong, flush suits merged, only one
   player's cards looked at, warm starts reading the wrong river. All are caught; the fourth only by this file.
4. `solver.rs` was over the 3,000-line limit, which fails `check-arch.sh --strict` in CI: two functions moved to `symmetry.rs`, unchanged.

**CUDA and NVIDIA Vulkan** (A40, `results/gpu_twins_cloud_2026-12-24_nvidia_a40`): 19 of 19 tests on each runtime, nothing refused on CUDA. The code was the
public commit 61deea219 plus this branch's `theta-postflop/src` as of 4b06b18b0 (`machine.txt` names the public commit only). On Vulkan the 3-way tests are
skipped as before (the device's compiler breaks double-float sums) and the 2-player ones use the f32-sums bar.

**Speed and memory** (4 cores, `--release`, to 0.05 %; time on / off, `raw/review3_speed_*.jsonl`): 4-bet pot K72r 0.49 to 0.79 (5 runs), tight 3-bet pot
A94r 0.67 to 0.72 (5 runs), the same iterations, exploitability and EVs to every digit. Library 3-bet pot A94r, where nothing merges: the same tree and
bits, 0.96, 0.97 and 1.19 (3 runs; noise). Never slower beyond noise.

**The switch**: `THETA_DEAD_RIVERS=0` is read at every build and estimate; through the program the answer is the same to the last bit
(2,085 nodes off, 1,053 on). Documented in `docs/USAGE.md` and `docs/reference/solver.md`.

**Suites** (`fast-test`, Linux, 4 cores):
- The whole workspace, 220 test binaries, `golden_cli` and `golden_api` among them (with `sqlite3`), no golden changed: all pass but
  `os::tests::a_signal_reaches_the_handler`, which fails when started from a background shell (SIGINT ignored) and passes in the foreground. The
  function move (4) came after: the dead-river, compact, warm-start, symmetry, golden and exploit tests were run again and pass. The doctests build.
- lavapipe, `THETA_GPU_TEST_SPOTS=medium`, the CubeCL filters of `gpu.yml`'s first test step: 36 pass, 1 ignored (compact on the GPU against the CPU among them).
- Type check for aarch64 macOS with `gpu,gpu-cubecl,gpu-cubecl-metal`, all targets: no errors. `pre-ci.sh` (check-arch strict, path-scan, secret-scan,
  ops, clippy): passes, with its two advisory warnings (rustfmt on files that were not clean before; Pio goldens, which pass). `check-docs.sh`: passes.
- Not run: Metal, WARP, public CI, the whole suite on a merge with another branch.

**Trial merges**: `main` and the other READY branches merge cleanly. By hand:
- `theta-cpu-speed-1223`: `solver.rs`, two neighbouring `use` lines, keep both. On that merge `dead_rivers`, `dead_rivers_true_gain`, `dead_rivers_default`,
  `compact_twins`, `warm_start`, `warm_resolve`, `symmetry`, `iso_paired` and `runout_menus` pass.
- `theta-autosize-complete`, `theta-bunching-default`, `theta-why-hands-check`, `theta-report-locked-gpu`: the golden `ops_json.txt`, record it again.
- `theta-why-hands-check`: `tests/exploit.rs`, two new tests at one place, keep both.
- `theta-report-locked-gpu`: `spots.rs`: its `set_up_tree` must also call `e.set_dead_rivers(a.dead_rivers)`, or a save opens into the wrong tree, and
  the second place keeps `set_unmerged_estimate`.
- `theta-bunching-default`, `theta-gpu-speed-1224`: `gpu_subtree.rs`'s `#define` line needs `PERM_ROWS` and the other branch's name with their
  arguments in the same order; `gpu/bounds.rs`, `gpu_cubecl.rs`, `subtree_plan/bounds.rs`: keep both sides. Any new permutation lookup must use 7 rows, not 6. Run
  `gpu_dead_rivers_tests` after either merge. Neither merge was built here.

**Verdict.** Safe and correct as the default on the CPU and on CubeCL (CUDA, Vulkan). Before it is the default on Metal, this must pass on the
Mac, with no test skipped and the strict 1-point bar (split sums) in use:
`THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests --nocapture`.
It covers the breadth-first, subtree and last-iterate shaders, each with one planted wrong mirror. The merge is one switch for all devices: merged before that run,
Metal solves narrow ranges with it too.
